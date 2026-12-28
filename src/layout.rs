//! Options, where the window goes, and what shape it is.

use std::fmt;

use tao::event_loop::EventLoopWindowTarget;
use tao::monitor::MonitorHandle;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Gdi::{
    CreateEllipticRgn, CreatePolygonRgn, CreateRoundRectRgn, SetWindowRgn, WINDING,
};

/// Gap between an anchored window and the edge of the monitor, in pixels.
const MARGIN: i32 = 24;
/// The least width and height of a window, in pixels.
pub const SMALLEST: u32 = 40;

#[derive(Default)]
pub struct Opts {
    arg: Option<String>,
    pub id: Option<String>,
    pub shape: Option<String>,
    pub mute: bool,
    pub shareable: bool,
    monitor: Option<usize>,
    size: Option<String>,
    at: Option<String>,
}

impl Opts {
    pub fn parse(args: &[String]) -> Result<Self, String> {
        let mut o = Opts::default();
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            let mut value = || args.next().cloned().ok_or(format!("{arg} needs a value"));
            match arg.as_str() {
                "--id" => {
                    let id = value()?;
                    // The id becomes a file name for generated pages.
                    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
                        return Err("--id takes letters, digits, - and _".into());
                    }
                    o.id = Some(id);
                }
                "--shape" => o.shape = Some(value()?),
                "--monitor" => {
                    o.monitor = Some(value()?.parse().map_err(|_| "--monitor takes a number")?)
                }
                "--size" => o.size = Some(value()?),
                "--at" => o.at = Some(value()?),
                "--mute" => o.mute = true,
                "--shareable" => o.shareable = true,
                flag if flag.starts_with("--") => return Err(format!("unknown option {flag}")),
                _ if o.arg.is_some() => return Err(format!("unexpected '{arg}'")),
                _ => o.arg = Some(arg.clone()),
            }
        }
        Ok(o)
    }

    pub fn arg(&self) -> Result<&str, String> {
        self.arg.as_deref().ok_or_else(|| "missing argument".into())
    }

    pub fn places(&self) -> bool {
        self.monitor.is_some() || self.size.is_some() || self.at.is_some()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

impl fmt::Display for Rect {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{},{} {}x{}", self.x, self.y, self.w, self.h)
    }
}

/// Monitors with the number Windows gives them (\\.\DISPLAY2 is 2).
fn monitors<T>(target: &EventLoopWindowTarget<T>) -> Vec<(usize, MonitorHandle)> {
    let mut all: Vec<_> = target
        .available_monitors()
        .filter_map(|m| Some((m.name()?.trim_start_matches(r"\\.\DISPLAY").parse().ok()?, m)))
        .collect();
    all.sort_by_key(|(n, _)| *n);
    all
}

fn area(m: &MonitorHandle) -> Rect {
    Rect { x: m.position().x, y: m.position().y, w: m.size().width, h: m.size().height }
}

pub fn describe_monitors<T>(target: &EventLoopWindowTarget<T>) -> String {
    let lines: Vec<_> = monitors(target)
        .iter()
        .map(|(n, m)| format!("{n}: {} scale {}", area(m), m.scale_factor()))
        .collect();
    lines.join("\n")
}

pub fn place<T>(
    opts: &Opts,
    now: Option<Rect>,
    target: &EventLoopWindowTarget<T>,
) -> Result<Rect, String> {
    let all = monitors(target);
    let holds = |r: &Rect, n: Rect| {
        let (cx, cy) = (n.x + n.w as i32 / 2, n.y + n.h as i32 / 2);
        (r.x..r.x + r.w as i32).contains(&cx) && (r.y..r.y + r.h as i32).contains(&cy)
    };
    let screen = match (opts.monitor, now) {
        (Some(n), _) => all
            .iter()
            .find(|(i, _)| *i == n)
            .map(|(_, m)| area(m))
            .ok_or_else(|| format!("no monitor {n}"))?,
        (None, now) => now
            .and_then(|n| all.iter().map(|(_, m)| area(m)).find(|r| holds(r, n)))
            .or_else(|| target.primary_monitor().map(|m| area(&m)))
            .ok_or("no monitor found")?,
    };
    place_on(screen, opts, now)
}

fn place_on(screen: Rect, opts: &Opts, now: Option<Rect>) -> Result<Rect, String> {
    let (w, h) = match (&opts.size, now) {
        (Some(s), _) => {
            let (w, h) = s.split_once('x').ok_or("--size looks like 800x600 or 50%x100%")?;
            (length(w, screen.w)?, length(h, screen.h)?)
        }
        (None, Some(n)) => (n.w, n.h),
        (None, None) => (screen.w * 2 / 5, screen.h * 3 / 5),
    };
    if w < SMALLEST || h < SMALLEST {
        return Err(format!("the window must be at least {SMALLEST}x{SMALLEST}"));
    }
    let (sw, sh, iw, ih) = (screen.w as i32, screen.h as i32, w as i32, h as i32);
    let (x, y) = match opts.at.as_deref() {
        Some(at) if at.contains(',') => {
            let (x, y) = at.split_once(',').unwrap();
            let number = |s: &str| s.trim().parse::<i32>().map_err(|_| format!("bad --at '{at}'"));
            (number(x)?, number(y)?)
        }
        // Resized in place: keep the corner where it is.
        None if opts.monitor.is_none() && now.is_some() => {
            let n = now.unwrap();
            (n.x - screen.x, n.y - screen.y)
        }
        at => {
            let at = at.unwrap_or("top-right");
            let known = ["center", "top", "bottom", "left", "right"];
            if !at.split('-').all(|p| known.contains(&p)) {
                return Err(format!("bad --at '{at}'"));
            }
            // A window as big as the screen gets no margin.
            let axis = |low: &str, high: &str, room: i32| {
                let margin = MARGIN.min(room.max(0) / 2);
                match () {
                    _ if at.contains(low) => margin,
                    _ if at.contains(high) => room - margin,
                    _ => room / 2,
                }
            };
            (axis("left", "right", sw - iw), axis("top", "bottom", sh - ih))
        }
    };
    Ok(Rect { x: screen.x + x, y: screen.y + y, w, h })
}

fn length(s: &str, whole: u32) -> Result<u32, String> {
    let bad = || format!("bad length '{s}'");
    match s.strip_suffix('%') {
        Some(p) => {
            let p: u32 = p.parse().map_err(|_| bad())?;
            if p > 100 { Err(bad()) } else { Ok(whole * p / 100) }
        }
        None => s.parse().ok().filter(|n| *n <= 16384).ok_or_else(bad),
    }
}

#[derive(Debug, PartialEq)]
pub enum Shape {
    Rect,
    Rounded,
    Circle,
    /// Corners as percentages of the window's width and height.
    Poly(Vec<(f64, f64)>),
}

impl Shape {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s {
            "rect" => Ok(Shape::Rect),
            "rounded" => Ok(Shape::Rounded),
            "circle" => Ok(Shape::Circle),
            _ => {
                let list = s.strip_prefix("poly:").ok_or_else(|| format!("unknown shape '{s}'"))?;
                let n: Vec<f64> = list
                    .split(',')
                    .map(|v| v.trim().parse().ok().filter(|n| (0.0..=100.0).contains(n)))
                    .collect::<Option<_>>()
                    .ok_or("poly takes numbers from 0 to 100")?;
                if n.len() < 6 || n.len() % 2 != 0 {
                    return Err("poly needs at least 3 X,Y pairs".into());
                }
                Ok(Shape::Poly(n.chunks(2).map(|p| (p[0], p[1])).collect()))
            }
        }
    }
}

pub fn apply_shape(hwnd: HWND, shape: &Shape, w: u32, h: u32) {
    let (iw, ih) = (w as i32, h as i32);
    unsafe {
        // Windows takes ownership of the region, so it is not freed here.
        let region = match shape {
            Shape::Rect => None,
            Shape::Rounded => Some(CreateRoundRectRgn(0, 0, iw + 1, ih + 1, 36, 36)),
            Shape::Circle => Some(CreateEllipticRgn(0, 0, iw + 1, ih + 1)),
            Shape::Poly(points) => {
                let points: Vec<_> = points
                    .iter()
                    .map(|(x, y)| POINT {
                        x: (x / 100.0 * w as f64) as i32,
                        y: (y / 100.0 * h as f64) as i32,
                    })
                    .collect();
                Some(CreatePolygonRgn(&points, WINDING))
            }
        };
        SetWindowRgn(hwnd, region, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PORTRAIT: Rect = Rect { x: -1440, y: -2043, w: 1440, h: 2560 };

    fn opts(s: &str) -> Result<Opts, String> {
        Opts::parse(&s.split_whitespace().map(String::from).collect::<Vec<_>>())
    }

    fn placed(s: &str, now: Option<Rect>) -> Result<Rect, String> {
        place_on(PORTRAIT, &opts(s)?, now)
    }

    #[test]
    fn anchors_on_a_monitor_with_negative_coordinates() {
        let r = |x, y, w, h| Ok(Rect { x, y, w, h });
        assert_eq!(placed("--size 400x400 --at top-left", None), r(-1416, -2019, 400, 400));
        assert_eq!(placed("--size 400x400 --at bottom-right", None), r(-424, 93, 400, 400));
        assert_eq!(placed("--size 400x400 --at center", None), r(-920, -963, 400, 400));
        assert_eq!(placed("--size 400x400 --at 10,20", None), r(-1430, -2023, 400, 400));
        assert_eq!(placed("--size 100%x100% --at top-left", None), r(-1440, -2043, 1440, 2560));
    }

    #[test]
    fn resizing_keeps_the_corner() {
        let now = Rect { x: -1000, y: -1000, w: 300, h: 300 };
        let expected = Rect { x: -1000, y: -1000, w: 500, h: 600 };
        assert_eq!(placed("--size 500x600", Some(now)), Ok(expected));
    }

    #[test]
    fn bad_input_is_refused() {
        for bad in ["--size 800", "--size 10x10", "--size 200%x10%", "--at sideways", "--at 1,b"] {
            assert!(placed(bad, None).is_err(), "{bad}");
        }
        for bad in ["--id ../x", "--nope", "a b", "--size"] {
            assert!(opts(bad).is_err(), "{bad}");
        }
        for bad in ["blob", "poly:1,2,3,4", "poly:0,0,50,50,101,0", "poly:0,0,50,50,1"] {
            assert!(Shape::parse(bad).is_err(), "{bad}");
        }
        assert_eq!(
            Shape::parse("poly:50,0,100,100,0,100"),
            Ok(Shape::Poly(vec![(50.0, 0.0), (100.0, 100.0), (0.0, 100.0)]))
        );
    }
}
