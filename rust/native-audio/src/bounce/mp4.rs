//! A film's file: one H.264 video track and one AAC-LC sound track in an
//! MPEG-4 file (ISO 14496-12/14/15), written as the samples arrive. The
//! codecs are the OS's (the page's WebCodecs encoder for the picture,
//! [`super::aac`] for the sound); this only boxes what they made.
//!
//! Layout: `ftyp`, one `mdat` holding the sound's packets then the
//! picture's samples (each in a chunk of its own), then `moov`. The picture
//! is constant frame rate, in presentation order (no reordered frames: the
//! encoder is asked for none, and [`Mp4Writer::video`] refuses a sample out
//! of order). The sound's edit list skips the encoder's priming, so frame N
//! of the picture and the sound at N / fps start together.
use super::Result;
use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};

/// The picture: its size, frame rate and the encoder's
/// AVCDecoderConfigurationRecord (WebCodecs' `decoderConfig.description`).
#[derive(Clone, Debug)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub avcc: Vec<u8>,
}
/// The sound: its rate, the frames the encoder primed before the music, the
/// music's frames and its AudioSpecificConfig.
#[derive(Clone, Debug)]
pub struct Sound {
    pub rate: u32,
    pub priming: u32,
    pub frames: u64,
    pub config: [u8; 2],
    pub bit_rate: u32,
}

#[derive(Default)]
struct Samples {
    sizes: Vec<u32>,
    offsets: Vec<u64>,
}

/// An MPEG-4 file being written: samples go into its `mdat` as they come;
/// [`Mp4Writer::finish`] writes the index (`moov`).
pub struct Mp4Writer {
    out: BufWriter<File>,
    at: u64,
    mdat: u64,
    sound: Samples,
    picture: Samples,
    keys: Vec<u32>,
}

/// A box: its size, its type and its content.
fn bx(kind: &[u8; 4], content: &[u8]) -> Vec<u8> {
    let mut b = Vec::with_capacity(content.len() + 8);
    b.extend_from_slice(&(content.len() as u32 + 8).to_be_bytes());
    b.extend_from_slice(kind);
    b.extend_from_slice(content);
    b
}
/// A full box: version and flags before its content.
fn full(kind: &[u8; 4], version: u8, flags: u32, content: &[u8]) -> Vec<u8> {
    let mut c = Vec::with_capacity(content.len() + 4);
    c.extend_from_slice(&((u32::from(version) << 24) | (flags & 0xff_ffff)).to_be_bytes());
    c.extend_from_slice(content);
    bx(kind, &c)
}
fn cat(parts: &[&[u8]]) -> Vec<u8> {
    parts.concat()
}
const MATRIX: [u32; 9] = [0x0001_0000, 0, 0, 0, 0x0001_0000, 0, 0, 0, 0x4000_0000];
/// The movie's timescale (milliseconds).
const MOVIE_SCALE: u32 = 1000;

fn u16b(v: u16) -> [u8; 2] {
    v.to_be_bytes()
}
fn u32b(v: u32) -> [u8; 4] {
    v.to_be_bytes()
}
/// An MPEG-4 descriptor (ISO 14496-1): its tag, its length, its content.
fn descriptor(tag: u8, content: &[u8]) -> Vec<u8> {
    let n = content.len() as u32;
    let mut d = vec![tag, 0x80 | ((n >> 21) & 0x7f) as u8, 0x80 | ((n >> 14) & 0x7f) as u8, 0x80 | ((n >> 7) & 0x7f) as u8, (n & 0x7f) as u8];
    d.extend_from_slice(content);
    d
}

impl Mp4Writer {
    /// Start a file in `file` (empty, at its start).
    pub fn create(file: File) -> Result<Self> {
        let mut out = BufWriter::with_capacity(1 << 20, file);
        let ftyp = bx(b"ftyp", &cat(&[b"isom", &u32b(0x200), b"isom", b"iso2", b"avc1", b"mp41"]));
        let mut w = || -> std::io::Result<()> {
            out.write_all(&ftyp)?;
            // mdat with a 64-bit size, patched at the end.
            out.write_all(&u32b(1))?;
            out.write_all(b"mdat")?;
            out.write_all(&0u64.to_be_bytes())
        };
        w().map_err(|e| format!("The film could not be written: {e}"))?;
        let mdat = ftyp.len() as u64;
        Ok(Self { out, at: mdat + 16, mdat, sound: Samples::default(), picture: Samples::default(), keys: Vec::new() })
    }
    fn put(&mut self, bytes: &[u8]) -> Result<u64> {
        let at = self.at;
        self.out.write_all(bytes).map_err(|e| format!("The film could not be written: {e}"))?;
        self.at += bytes.len() as u64;
        Ok(at)
    }
    /// One AAC packet of the sound (in order).
    pub fn sound(&mut self, packet: &[u8]) -> Result<()> {
        let at = self.put(packet)?;
        self.sound.offsets.push(at);
        self.sound.sizes.push(packet.len() as u32);
        Ok(())
    }
    /// Picture samples so far.
    pub fn frames(&self) -> u32 {
        self.picture.sizes.len() as u32
    }
    /// The next picture sample (an access unit in AVCC form: length-prefixed
    /// NAL units) and whether it is a key frame.
    pub fn video(&mut self, sample: &[u8], key: bool) -> Result<()> {
        if self.picture.sizes.is_empty() && !key {
            return Err("The film's first frame is not a key frame.".into());
        }
        let at = self.put(sample)?;
        self.picture.offsets.push(at);
        self.picture.sizes.push(sample.len() as u32);
        if key {
            self.keys.push(self.picture.sizes.len() as u32);
        }
        Ok(())
    }
    /// Write the index and put the file on disk.
    pub fn finish(mut self, picture: &Picture, sound: &Sound) -> Result<File> {
        if self.picture.sizes.is_empty() {
            return Err("The film has no frames.".into());
        }
        let end = self.at;
        let moov = self.moov(picture, sound);
        self.put(&moov)?;
        let mut file = self.out.into_inner().map_err(|e| format!("The film could not be written: {e}"))?;
        let size = end - self.mdat;
        file.seek(SeekFrom::Start(self.mdat + 8))
            .and_then(|_| file.write_all(&size.to_be_bytes()))
            .and_then(|_| file.sync_all())
            .map_err(|e| format!("The film could not be written: {e}"))?;
        Ok(file)
    }
    fn moov(&self, picture: &Picture, sound: &Sound) -> Vec<u8> {
        let frames = self.picture.sizes.len() as u64;
        let video_ms = frames * u64::from(MOVIE_SCALE) / u64::from(picture.fps);
        let sound_ms = (sound.frames * u64::from(MOVIE_SCALE)).div_ceil(u64::from(sound.rate));
        let duration = video_ms.max(sound_ms) as u32;
        let mut mvhd = Vec::new();
        mvhd.extend_from_slice(&u32b(0)); // created
        mvhd.extend_from_slice(&u32b(0)); // modified
        mvhd.extend_from_slice(&u32b(MOVIE_SCALE));
        mvhd.extend_from_slice(&u32b(duration));
        mvhd.extend_from_slice(&u32b(0x0001_0000)); // rate 1.0
        mvhd.extend_from_slice(&u16b(0x0100)); // volume 1.0
        mvhd.extend_from_slice(&[0; 10]);
        for m in MATRIX {
            mvhd.extend_from_slice(&u32b(m));
        }
        mvhd.extend_from_slice(&[0; 24]);
        mvhd.extend_from_slice(&u32b(3)); // next track id
        let video = self.video_trak(picture, video_ms as u32);
        let audio = self.sound_trak(sound, sound_ms as u32);
        bx(b"moov", &cat(&[&full(b"mvhd", 0, 0, &mvhd), &video, &audio]))
    }
    fn tkhd(id: u32, duration: u32, volume: u16, width: u32, height: u32) -> Vec<u8> {
        let mut t = Vec::new();
        t.extend_from_slice(&u32b(0));
        t.extend_from_slice(&u32b(0));
        t.extend_from_slice(&u32b(id));
        t.extend_from_slice(&u32b(0));
        t.extend_from_slice(&u32b(duration));
        t.extend_from_slice(&[0; 8]);
        t.extend_from_slice(&u16b(0)); // layer
        t.extend_from_slice(&u16b(0)); // alternate group
        t.extend_from_slice(&u16b(volume));
        t.extend_from_slice(&u16b(0));
        for m in MATRIX {
            t.extend_from_slice(&u32b(m));
        }
        t.extend_from_slice(&u32b(width << 16));
        t.extend_from_slice(&u32b(height << 16));
        // enabled, in the movie, in its preview
        full(b"tkhd", 0, 7, &t)
    }
    fn mdhd(scale: u32, duration: u64) -> Vec<u8> {
        let mut m = Vec::new();
        m.extend_from_slice(&u32b(0));
        m.extend_from_slice(&u32b(0));
        m.extend_from_slice(&u32b(scale));
        m.extend_from_slice(&u32b(duration.min(u64::from(u32::MAX)) as u32));
        m.extend_from_slice(&u16b(0x55c4)); // 'und'
        m.extend_from_slice(&u16b(0));
        full(b"mdhd", 0, 0, &m)
    }
    fn hdlr(kind: &[u8; 4], name: &str) -> Vec<u8> {
        let mut h = vec![0; 4];
        h.extend_from_slice(kind);
        h.extend_from_slice(&[0; 12]);
        h.extend_from_slice(name.as_bytes());
        h.push(0);
        full(b"hdlr", 0, 0, &h)
    }
    fn dinf() -> Vec<u8> {
        let url = full(b"url ", 0, 1, &[]);
        bx(b"dinf", &full(b"dref", 0, 0, &cat(&[&u32b(1), &url])))
    }
    /// Every sample in a chunk of its own: offsets, sizes, one stsc entry.
    fn table(samples: &Samples) -> Vec<u8> {
        let stsc = full(b"stsc", 0, 0, &cat(&[&u32b(1), &u32b(1), &u32b(1), &u32b(1)]));
        let mut stsz = Vec::with_capacity(samples.sizes.len() * 4 + 8);
        stsz.extend_from_slice(&u32b(0));
        stsz.extend_from_slice(&u32b(samples.sizes.len() as u32));
        for s in &samples.sizes {
            stsz.extend_from_slice(&u32b(*s));
        }
        let mut co64 = Vec::with_capacity(samples.offsets.len() * 8 + 4);
        co64.extend_from_slice(&u32b(samples.offsets.len() as u32));
        for o in &samples.offsets {
            co64.extend_from_slice(&o.to_be_bytes());
        }
        cat(&[&stsc, &full(b"stsz", 0, 0, &stsz), &full(b"co64", 0, 0, &co64)])
    }
    fn video_trak(&self, p: &Picture, duration_ms: u32) -> Vec<u8> {
        let scale = p.fps * 1000;
        let frames = self.picture.sizes.len() as u32;
        let mut avc1 = vec![0; 6];
        avc1.extend_from_slice(&u16b(1)); // data reference
        avc1.extend_from_slice(&[0; 16]);
        avc1.extend_from_slice(&u16b(p.width as u16));
        avc1.extend_from_slice(&u16b(p.height as u16));
        avc1.extend_from_slice(&u32b(0x0048_0000));
        avc1.extend_from_slice(&u32b(0x0048_0000));
        avc1.extend_from_slice(&u32b(0));
        avc1.extend_from_slice(&u16b(1)); // frames per sample
        let mut name = [0u8; 32];
        let label = b"NOTE";
        name[0] = label.len() as u8;
        name[1..1 + label.len()].copy_from_slice(label);
        avc1.extend_from_slice(&name);
        avc1.extend_from_slice(&u16b(0x18));
        avc1.extend_from_slice(&u16b(0xffff));
        avc1.extend_from_slice(&bx(b"avcC", &p.avcc));
        // Square pixels, BT.709 colours (as the encoder tags its stream).
        avc1.extend_from_slice(&bx(b"pasp", &cat(&[&u32b(1), &u32b(1)])));
        let stsd = full(b"stsd", 0, 0, &cat(&[&u32b(1), &bx(b"avc1", &avc1)]));
        let stts = full(b"stts", 0, 0, &cat(&[&u32b(1), &u32b(frames), &u32b(1000)]));
        let mut stss = Vec::with_capacity(self.keys.len() * 4 + 4);
        stss.extend_from_slice(&u32b(self.keys.len() as u32));
        for k in &self.keys {
            stss.extend_from_slice(&u32b(*k));
        }
        let stbl = bx(b"stbl", &cat(&[&stsd, &stts, &full(b"stss", 0, 0, &stss), &Self::table(&self.picture)]));
        let vmhd = full(b"vmhd", 0, 1, &[0; 8]);
        let minf = bx(b"minf", &cat(&[&vmhd, &Self::dinf(), &stbl]));
        let mdia = bx(b"mdia", &cat(&[&Self::mdhd(scale, u64::from(frames) * 1000), &Self::hdlr(b"vide", "NOTE visual"), &minf]));
        bx(b"trak", &cat(&[&Self::tkhd(1, duration_ms, 0, p.width, p.height), &mdia]))
    }
    fn sound_trak(&self, s: &Sound, duration_ms: u32) -> Vec<u8> {
        let packets = self.sound.sizes.len() as u32;
        let es_ds = {
            let max = self.sound.sizes.iter().copied().max().unwrap_or(0);
            let mut config = vec![0x40, 0x15];
            config.extend_from_slice(&u32b(max)[1..]); // buffer size, 24 bits
            config.extend_from_slice(&u32b(s.bit_rate));
            config.extend_from_slice(&u32b(s.bit_rate));
            config.extend_from_slice(&descriptor(5, &s.config));
            let mut es = u16b(2).to_vec(); // ES id: the track
            es.push(0);
            es.extend_from_slice(&descriptor(4, &config));
            es.extend_from_slice(&descriptor(6, &[2]));
            full(b"esds", 0, 0, &descriptor(3, &es))
        };
        let mut mp4a = vec![0; 6];
        mp4a.extend_from_slice(&u16b(1));
        mp4a.extend_from_slice(&[0; 8]);
        mp4a.extend_from_slice(&u16b(2)); // channels
        mp4a.extend_from_slice(&u16b(16));
        mp4a.extend_from_slice(&[0; 4]);
        mp4a.extend_from_slice(&u32b(s.rate << 16));
        mp4a.extend_from_slice(&es_ds);
        let stsd = full(b"stsd", 0, 0, &cat(&[&u32b(1), &bx(b"mp4a", &mp4a)]));
        let stts = full(b"stts", 0, 0, &cat(&[&u32b(1), &u32b(packets), &u32b(super::aac::PACKET_FRAMES)]));
        let stbl = bx(b"stbl", &cat(&[&stsd, &stts, &Self::table(&self.sound)]));
        let smhd = full(b"smhd", 0, 0, &[0; 4]);
        let minf = bx(b"minf", &cat(&[&smhd, &Self::dinf(), &stbl]));
        let media = u64::from(packets) * u64::from(super::aac::PACKET_FRAMES);
        let mdia = bx(b"mdia", &cat(&[&Self::mdhd(s.rate, media), &Self::hdlr(b"soun", "NOTE sound"), &minf]));
        // The music starts after the encoder's priming and lasts its frames.
        let elst = full(b"elst", 0, 0, &cat(&[&u32b(1), &u32b(duration_ms), &u32b(s.priming), &u32b(0x0001_0000)]));
        bx(b"trak", &cat(&[&Self::tkhd(2, duration_ms, 0x0100, 0, 0), &bx(b"edts", &elst), &mdia]))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The boxes of `bytes` at one level: (type, content).
    pub(crate) fn boxes(bytes: &[u8]) -> Vec<([u8; 4], &[u8])> {
        let mut out = Vec::new();
        let mut at = 0;
        while at + 8 <= bytes.len() {
            let mut size = u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap()) as u64;
            let kind: [u8; 4] = bytes[at + 4..at + 8].try_into().unwrap();
            let mut head = 8;
            if size == 1 {
                size = u64::from_be_bytes(bytes[at + 8..at + 16].try_into().unwrap());
                head = 16;
            }
            out.push((kind, &bytes[at + head..at + size as usize]));
            at += size as usize;
        }
        out
    }
    pub(crate) fn find<'a>(bytes: &'a [u8], path: &[&[u8; 4]]) -> Option<&'a [u8]> {
        let (first, rest) = path.split_first()?;
        let (_, content) = boxes(bytes).into_iter().find(|(k, _)| k == *first)?;
        if rest.is_empty() {
            Some(content)
        } else {
            find(content, rest)
        }
    }

    #[test]
    fn a_film_boxes_its_samples_and_skips_the_sounds_priming() {
        let path = std::env::temp_dir().join(format!("note-mp4-test-{}.mp4", std::process::id()));
        let file = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(true).open(&path).unwrap();
        let mut w = Mp4Writer::create(file).unwrap();
        assert!(w.video(&[0, 0, 0, 1, 0x41], false).is_err(), "a film starts on a key frame");
        for i in 0..5u8 {
            w.sound(&[i; 10]).unwrap();
        }
        for i in 0..4u8 {
            w.video(&[0, 0, 0, 2, 0x65, i], i % 2 == 0).unwrap();
        }
        let picture = Picture { width: 1920, height: 1080, fps: 30, avcc: vec![1, 0x64, 0, 0x28, 0xff, 0xe0, 0x00] };
        let sound = Sound { rate: 48_000, priming: 2112, frames: 3000, config: [0x11, 0x90], bit_rate: 256_000 };
        w.finish(&picture, &sound).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        let top: Vec<[u8; 4]> = boxes(&bytes).iter().map(|(k, _)| *k).collect();
        assert_eq!(top, [*b"ftyp", *b"mdat", *b"moov"]);
        let mdat = find(&bytes, &[b"mdat"]).unwrap();
        assert_eq!(mdat.len(), 5 * 10 + 4 * 6);
        let traks: Vec<_> = boxes(find(&bytes, &[b"moov"]).unwrap()).into_iter().filter(|(k, _)| k == b"trak").collect();
        assert_eq!(traks.len(), 2);
        let video = traks[0].1;
        let stss = find(video, &[b"mdia", b"minf", b"stbl", b"stss"]).unwrap();
        assert_eq!(&stss[4..], &[0, 0, 0, 2, 0, 0, 0, 1, 0, 0, 0, 3]);
        let mdhd = find(video, &[b"mdia", b"mdhd"]).unwrap();
        assert_eq!(u32::from_be_bytes(mdhd[12..16].try_into().unwrap()), 30_000);
        assert_eq!(u32::from_be_bytes(mdhd[16..20].try_into().unwrap()), 4000);
        let audio = traks[1].1;
        let elst = find(audio, &[b"edts", b"elst"]).unwrap();
        assert_eq!(u32::from_be_bytes(elst[12..16].try_into().unwrap()), 2112, "the priming is skipped");
        assert_eq!(u32::from_be_bytes(elst[8..12].try_into().unwrap()), 63, "3000 frames at 48 kHz, in ms");
        // Each sample's offset is where its bytes are.
        let co64 = find(video, &[b"mdia", b"minf", b"stbl", b"co64"]).unwrap();
        let first = u64::from_be_bytes(co64[8..16].try_into().unwrap()) as usize;
        assert_eq!(&bytes[first..first + 6], &[0, 0, 0, 2, 0x65, 0]);
    }
}
