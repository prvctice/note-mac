# Scenes

The visuals NOTE draws above the keys. [The catalog](../src/core/scene-catalog.ts) lists the sixteen that ship, with names, groups, looks and settings. Folder names differ from scene names in a few places.

| Folder | Scene |
| --- | --- |
| `aquarium/`, `blue-hour/`, `constellation/`, `galaxy/`, `halation/`, `murmuration/`, `phosphor-cat/`, `prism/`, `shimmer/`, `signal/`, `static/` | The scene of the same name |
| `clouds/` | Cumulus |
| `living-garden/` | Living Garden |
| `night-passage/` | Night Passage |
| `overflow/` | Dance Floor |
| `shared-pool/` | Pool, and the renderer it shares |
| `gl/`, `systems/`, `walk/` | Shared code |

## Folder, camera and street cameras

Signal and Shimmer play footage. Besides the clips that come with them, each offers three sources under **Visual**.

**Folder** (Mac app). Choose a folder of videos. NOTE plays them muted, in natural filename order, as a loop, and skips files it cannot decode. Click or drag the timeline under the filename to seek. **Previous**, **Next** and **Change folder…** work while you play, and the other scene can reuse the selection. NOTE holds the files in memory until it quits, and reads the directory again only when you choose it again.

**Camera.** Once you allow access, the first camera in the list starts. Use the dropdown to switch. Front-facing cameras start mirrored. **Mirror** flips the picture, including on Video Out, and is remembered for that camera until you quit. Choose **Clips** or another scene to stop capture. NOTE requests video only. Saved songs reopen with clips. Offline video export is not supported for Camera or Folder.

**Live.** Street cameras in [Keelung](https://www.klcg.gov.tw/tw/tourism/3259-110276.html) and [Taichung](https://data.gov.tw/en/datasets/83750) under [the Open Government Data License](https://data.gov.tw/en/license). Mingde Road gives neon reflections, Fengjia the night market district and Station Front the streets around Taichung Station. Devices with native HLS playback also offer Bergen, Oslo, Askøy Bridge and Storavatn from [Statens vegvesen](https://dataut.vegvesen.no/dataset/webkamera) under [NLOD](https://data.norge.no/nlod/en/2.0). **Shuffle** cycles through the Keelung and Taichung cameras in random order, about 30 seconds each, holding each picture until the next feed connects; it continues with the Visual panel closed. Turning Shuffle off holds the current feed, and choosing a location ends it.

Only the Live choice contacts a provider. It needs an internet connection and never requests a camera or microphone. Choosing Clips or leaving the scene closes the stream. If a feed drops, choose the location again. For performances and recordings, use **Copy credit** and include the acknowledgment for each source (during Shuffle it covers both cities). Review footage for personal information before posting.
