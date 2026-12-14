//! Measurement only (feature `interpose`, native macOS): the C math symbols
//! Rust's std calls, defined in the probe binary so that its calls bind
//! here rather than to Apple's libm. `NOTE_PARITY_LIBM` (a comma-separated
//! list of the C names below, or `all`) selects which run Rust's `libm`
//! crate, the implementation `wasm32-unknown-unknown` uses; the others call
//! through to Apple's own (`dlsym(RTLD_NEXT)`). `hypot-cr` makes `hypot`
//! correctly rounded (WebAssembly's std `hypot` is; `libm::hypot` is not). Switching one function at a
//! time names the functions behind each native/WebAssembly difference.
use std::ffi::{c_char, c_void};
use std::sync::OnceLock;

extern "C" {
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}
const RTLD_NEXT: *mut c_void = -1isize as *mut c_void;

fn selected(name: &str) -> bool {
    static LIST: OnceLock<Vec<String>> = OnceLock::new();
    let list = LIST.get_or_init(|| {
        std::env::var("NOTE_PARITY_LIBM")
            .unwrap_or_default()
            .split(',')
            .map(str::to_owned)
            .collect()
    });
    let excluded = list.iter().any(|n| n.strip_prefix('-') == Some(name));
    !excluded && list.iter().any(|n| n == name || n == "all")
}

macro_rules! one {
    ($name:ident, $t:ty, $libm:path) => {
        #[no_mangle]
        pub extern "C" fn $name(x: $t) -> $t {
            static NEXT: OnceLock<(bool, usize)> = OnceLock::new();
            let (portable, next) = *NEXT.get_or_init(|| {
                let symbol = concat!(stringify!($name), "\0");
                // SAFETY: a NUL-terminated name; the result is checked.
                let f = unsafe { dlsym(RTLD_NEXT, symbol.as_ptr().cast()) };
                assert!(!f.is_null(), "no system {}", stringify!($name));
                (selected(stringify!($name)), f as usize)
            });
            if portable {
                $libm(x)
            } else {
                // SAFETY: the system's function of this C signature.
                let f: extern "C" fn($t) -> $t = unsafe { std::mem::transmute(next) };
                f(x)
            }
        }
    };
}
macro_rules! two {
    ($name:ident, $t:ty, $libm:path) => {
        #[no_mangle]
        pub extern "C" fn $name(x: $t, y: $t) -> $t {
            static NEXT: OnceLock<(bool, usize)> = OnceLock::new();
            let (portable, next) = *NEXT.get_or_init(|| {
                let symbol = concat!(stringify!($name), "\0");
                // SAFETY: a NUL-terminated name; the result is checked.
                let f = unsafe { dlsym(RTLD_NEXT, symbol.as_ptr().cast()) };
                assert!(!f.is_null(), "no system {}", stringify!($name));
                (selected(stringify!($name)), f as usize)
            });
            if portable {
                $libm(x, y)
            } else {
                // SAFETY: the system's function of this C signature.
                let f: extern "C" fn($t, $t) -> $t = unsafe { std::mem::transmute(next) };
                f(x, y)
            }
        }
    };
}
one!(sin, f64, libm::sin);
one!(cos, f64, libm::cos);
one!(tan, f64, libm::tan);
one!(exp, f64, libm::exp);
one!(exp2, f64, libm::exp2);
one!(log, f64, libm::log);
one!(log2, f64, libm::log2);
one!(log10, f64, libm::log10);
one!(tanh, f64, libm::tanh);
one!(atan, f64, libm::atan);
one!(cbrt, f64, libm::cbrt);
one!(expm1, f64, libm::expm1);
one!(log1p, f64, libm::log1p);
one!(sinh, f64, libm::sinh);
one!(cosh, f64, libm::cosh);
one!(asin, f64, libm::asin);
one!(acos, f64, libm::acos);
two!(pow, f64, libm::pow);
two!(atan2, f64, libm::atan2);
two!(hypot, f64, hypot_choice);

/// `hypot` for the bisect: `NOTE_PARITY_LIBM` containing `hypot-cr` gives
/// a correctly rounded one ([`cr_hypot`]); else `libm::hypot`.
fn hypot_choice(x: f64, y: f64) -> f64 {
    static CR: OnceLock<bool> = OnceLock::new();
    if *CR.get_or_init(|| selected("hypot-cr")) {
        cr_hypot(x, y)
    } else {
        libm::hypot(x, y)
    }
}
/// sqrt(x² + y²) correctly rounded (to nearest), for finite inputs within
/// 2^±500 (audio's): the sum of squares as a double-double (fused
/// multiply-add products), then of the neighbours of its square root the
/// one whose square lies nearest it.
pub fn cr_hypot(x: f64, y: f64) -> f64 {
    let (a, b) = (x.abs(), y.abs());
    if !a.is_finite() || !b.is_finite() {
        return libm::hypot(x, y);
    }
    let (a, b) = if a >= b { (a, b) } else { (b, a) };
    if b == 0.0 {
        return a;
    }
    let p1 = a * a;
    let e1 = a.mul_add(a, -p1);
    let p2 = b * b;
    let e2 = b.mul_add(b, -p2);
    let s = p1 + p2;
    let bv = s - p1;
    let sum_err = (p1 - (s - bv)) + (p2 - bv);
    let lo = sum_err + e1 + e2;
    let h = s.sqrt();
    let mut best = h;
    let mut best_d = f64::INFINITY;
    for c in [
        f64::from_bits(h.to_bits() - 1),
        h,
        f64::from_bits(h.to_bits() + 1),
    ] {
        let p = c * c;
        let q = c.mul_add(c, -p);
        let d = ((s - p) - q + lo).abs();
        if d < best_d {
            best_d = d;
            best = c;
        }
    }
    best
}
one!(sinf, f32, libm::sinf);
one!(cosf, f32, libm::cosf);
one!(tanf, f32, libm::tanf);
one!(expf, f32, libm::expf);
one!(exp2f, f32, libm::exp2f);
one!(logf, f32, libm::logf);
one!(log2f, f32, libm::log2f);
one!(log10f, f32, libm::log10f);
one!(tanhf, f32, libm::tanhf);
one!(atanf, f32, libm::atanf);
one!(cbrtf, f32, libm::cbrtf);
two!(powf, f32, libm::powf);
two!(atan2f, f32, libm::atan2f);
two!(hypotf, f32, libm::hypotf);

/// Apple's compiler turns `x.sin()` beside `x.cos()` into one call of
/// `__sincos_stret`, and `10f64.powf(x)` into `__exp10(x)`; WebAssembly
/// keeps the separate `sin` and `cos` and the `pow`. Selected (`sincos`,
/// `exp10`), these give WebAssembly's answers.
#[repr(C)]
pub struct SinCos {
    sin: f64,
    cos: f64,
}
#[no_mangle]
pub extern "C" fn __sincos_stret(x: f64) -> SinCos {
    static NEXT: OnceLock<(bool, usize)> = OnceLock::new();
    let (portable, next) = *NEXT.get_or_init(|| {
        // SAFETY: a NUL-terminated name; the result is checked.
        let f = unsafe { dlsym(RTLD_NEXT, c"__sincos_stret".as_ptr()) };
        assert!(!f.is_null(), "no system __sincos_stret");
        (selected("sincos"), f as usize)
    });
    if portable {
        SinCos {
            sin: libm::sin(x),
            cos: libm::cos(x),
        }
    } else {
        // SAFETY: the system's function of this C signature.
        let f: extern "C" fn(f64) -> SinCos = unsafe { std::mem::transmute(next) };
        f(x)
    }
}
#[no_mangle]
pub extern "C" fn __exp10(x: f64) -> f64 {
    static NEXT: OnceLock<(bool, usize)> = OnceLock::new();
    let (portable, next) = *NEXT.get_or_init(|| {
        // SAFETY: a NUL-terminated name; the result is checked.
        let f = unsafe { dlsym(RTLD_NEXT, c"__exp10".as_ptr()) };
        assert!(!f.is_null(), "no system __exp10");
        (selected("exp10"), f as usize)
    });
    if portable {
        libm::pow(10.0, x)
    } else {
        // SAFETY: the system's function of this C signature.
        let f: extern "C" fn(f64) -> f64 = unsafe { std::mem::transmute(next) };
        f(x)
    }
}

/// Every C name defined here.
pub const NAMES: [&str; 34] = [
    "sin", "cos", "tan", "exp", "exp2", "log", "log2", "log10", "tanh", "atan", "cbrt", "expm1",
    "log1p", "sinh", "cosh", "asin", "acos", "pow", "atan2", "hypot", "sinf", "cosf", "tanf",
    "expf", "exp2f", "logf", "log2f", "log10f", "tanhf", "atanf", "cbrtf", "powf", "atan2f",
    "hypotf",
];
