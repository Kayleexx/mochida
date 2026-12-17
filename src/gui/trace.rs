//! Optional diagnostic data for the software buffer that was submitted.
use crate::{model::Sample, world::Actor};
use std::fmt::Write as _;
use std::io::{BufWriter, Write as _};

pub(super) fn intersection(a: [i32; 4], b: [i32; 4]) -> [i32; 4] {
    [
        a[0].max(b[0]),
        a[1].max(b[1]),
        a[2].min(b[2]),
        a[3].min(b[3]),
    ]
}

pub(super) struct Scene<'a> {
    pub ms: u64,
    pub sample: &'a Sample,
    pub replay: bool,
    pub fixed: bool,
    pub field: bool,
    pub initialized: bool,
    pub view: (i32, i32, i32, i32, i32),
    pub clip: [i32; 4],
}

pub(super) struct Presented {
    output: BufWriter<std::fs::File>,
    frame: String,
    number: usize,
    actors: usize,
    events: Vec<(u64, u64, &'static str)>,
}

impl Presented {
    pub(super) fn open() -> Option<Self> {
        let path = std::env::var_os("MOCHIDA_FRAME_TRACE")?;
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .ok()?;
        let mut output = BufWriter::new(file);
        let _ = write!(output, "{{\"version\":2,\"terrain\":[");
        for y in 0..540 {
            if y != 0 {
                let _ = write!(output, ",");
            }
            let mut intervals = Vec::new();
            let mut start = None;
            for x in -34..=crate::terrain::W + 34 {
                let ground = if (0..crate::terrain::W).contains(&x) {
                    crate::terrain::standable(x, y)
                } else {
                    x < crate::terrain::W + 34
                        && (crate::terrain::GRASS_TOP..=crate::terrain::CAVE_BOTTOM).contains(&y)
                };
                match (start, ground) {
                    (None, true) => start = Some(x),
                    (Some(left), false) => {
                        intervals.push([left, x]);
                        start = None;
                    }
                    _ => (),
                }
            }
            if let Some(left) = start {
                intervals.push([left, crate::terrain::W + 35]);
            }
            let _ = write!(output, "{intervals:?}");
        }
        use crate::terrain;
        let geometry = serde_json::json!({
            "houses": terrain::HOUSES,
            "fences": terrain::FENCES,
            "river": (0..540).map(terrain::river).collect::<Vec<_>>(),
            "bridge": [terrain::BRIDGE_X, terrain::BRIDGE_Y, terrain::BRIDGE_HALF],
            "cave": [terrain::CAVE_ART_TOP, terrain::CAVE_TOP, terrain::CAVE_BOTTOM],
            "meadow": terrain::GRASS_TOP,
        });
        let _ = writeln!(output, "],\"geometry\":{geometry}}}");
        Some(Self {
            output,
            frame: String::with_capacity(8192),
            number: 0,
            actors: 0,
            events: Vec::new(),
        })
    }

    pub(super) fn events(&mut self, events: &[(u64, u64, &'static str)]) {
        self.events.clear();
        self.events.extend_from_slice(events);
    }

    pub(super) fn begin(&mut self, scene: Scene<'_>) {
        let Scene {
            ms,
            sample,
            replay,
            fixed,
            field,
            initialized,
            view: (ox, oy, z, mx, my),
            clip,
        } = scene;
        let sample_time = sample.time;
        self.frame.clear();
        self.actors = 0;
        let replay = u8::from(replay);
        let fixed = u8::from(fixed);
        let partial = sample.degraded || sample.enumeration_incomplete;
        let _ = write!(
            self.frame,
            "{{\"version\":2,\"ms\":{ms},\"sample\":{sample_time},\"partial\":{partial},\"replay\":{replay},\"fixed\":{fixed},\"field\":{field},\"initialized\":{initialized},\"view\":[{ox},{oy},{z},{mx},{my}],\"clip\":{clip:?},\"a\":[",
        );
    }

    pub(super) fn actor(
        &mut self,
        a: &Actor,
        [l, t, size]: [i32; 3],
        pixels: Option<&[u32; 576]>,
        clip: [i32; 4],
        field: bool,
        why: &'static str,
    ) {
        if self.actors != 0 {
            self.frame.push(',');
        }
        self.actors += 1;
        let _ = write!(
            self.frame,
            "{{\"body\":{},\"origin\":{},\"pid\":{},\"start\":{},\"kind\":{},\"count\":{},\"life\":{},\"x\":{},\"y\":{},\"size\":{},\"frame\":{},\"ground\":[{},{}],\"stamp\":[{l},{t},{size}],",
            a.body,
            a.origin,
            a.id.pid,
            a.id.start,
            a.kind,
            a.count,
            a.life.index(),
            a.x,
            a.y,
            a.size,
            a.frame,
            a.ground.0,
            a.ground.1,
        );
        let _ = write!(self.frame, "\"why\":\"{why}\",\"bounds\":");
        let bounds = pixels.and_then(|pixels| {
            let ceil = |p: i32| (p * size + 23) / 24;
            let mut bb = [l + size, t + size, l, t];
            // Stamp's nearest-neighbour expansion does not paint every source
            // pixel when the destination sprite is smaller than 24 pixels.
            for (i, &color) in pixels.iter().enumerate() {
                let (x, y) = ((i % 24) as i32, (i / 24) as i32);
                let [x0, y0, x1, y1] = [ceil(x), ceil(y), ceil(x + 1), ceil(y + 1)];
                if color != 0 && x0 < x1 && y0 < y1 {
                    bb = [
                        bb[0].min(l + x0),
                        bb[1].min(t + y0),
                        bb[2].max(l + x1),
                        bb[3].max(t + y1),
                    ];
                }
            }
            (bb[0] < bb[2] && bb[1] < bb[3]).then_some(bb)
        });
        if let Some(bb) = bounds {
            let v = intersection(bb, clip);
            let _ = write!(self.frame, "{bb:?},\"visible\":");
            if field && v[0] < v[2] && v[1] < v[3] {
                let _ = write!(self.frame, "{v:?}");
            } else {
                self.frame.push_str("null");
            }
        } else {
            self.frame.push_str("null,\"visible\":null");
        }
        self.frame.push('}');
    }

    pub(super) fn submit(&mut self, us: i64, scale: u32, width: u32, height: u32) {
        if self.frame.is_empty() {
            return;
        }
        self.number += 1;
        self.frame.push_str("],\"e\":[");
        for (i, (ms, body, why)) in self.events.iter().enumerate() {
            if i > 0 {
                self.frame.push(',');
            }
            let _ = write!(self.frame, "[{ms},{body},\"{why}\"]");
        }
        self.events.clear();
        let _ = writeln!(
            self.frame,
            "],\"n\":{},\"us\":{us},\"sequence\":{},\"output\":[{width},{height},{scale}]}}",
            self.actors, self.number,
        );
        let _ = self.output.write_all(self.frame.as_bytes());
        let _ = self.output.flush();
        self.frame.clear();
    }
}
