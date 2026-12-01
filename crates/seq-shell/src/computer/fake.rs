//! A screen for the tests: windows in memory, each painted one colour, and every input recorded instead of sent.
use super::*;

#[derive(Default)]
pub struct FakeScreen {
    /// Front first.
    pub wins: Mutex<Vec<Win>>,
    pub sent: Mutex<Vec<Input>>,
    pub front: Mutex<Option<u64>>,
    /// Windows whose focus request the OS refuses (focus stealing prevention).
    pub stubborn: Mutex<Vec<u64>>,
    pub elevated: Mutex<Vec<u64>>,
    pub elements: Mutex<Vec<Element>>,
    pub password: AtomicBool,
    pub locked: AtomicBool,
    pub pointer: Mutex<(i32, i32)>,
    /// The capture is this many times the reported size (a DPI mismatch).
    pub capture_ratio: Mutex<Option<f64>>,
    /// Controls Accessibility can press, by name, and the ones it pressed.
    pub pressable: Mutex<Vec<String>>,
    pub pressed: Mutex<Vec<String>>,
}

pub fn win(id: u64, exe: &str, x: i32, y: i32, w: u32, h: u32) -> Win {
    Win {
        id,
        pid: 1000 + id as u32,
        exe: exe.into(),
        publisher: "Test Publisher".into(),
        product: exe.trim_end_matches(".exe").to_string(),
        title: format!("{exe} window"),
        x,
        y,
        w,
        h,
        minimized: false,
    }
}

impl FakeScreen {
    pub fn with(wins: Vec<Win>) -> Arc<FakeScreen> {
        let f = FakeScreen::default();
        *f.front.lock().unwrap() = wins.first().map(|w| w.id);
        *f.wins.lock().unwrap() = wins;
        Arc::new(f)
    }
    pub fn sent(&self) -> Vec<Input> {
        self.sent.lock().unwrap().clone()
    }
}

impl Screen for FakeScreen {
    fn windows(&self) -> Result<Vec<Win>, String> {
        Ok(self.wins.lock().unwrap().clone())
    }
    fn capture(&self, w: &Win) -> Result<Frame, String> {
        let r = self.capture_ratio.lock().unwrap().unwrap_or(1.0);
        let (cw, ch) = ((w.w as f64 * r) as u32, (w.h as f64 * r) as u32);
        let c = (w.id * 40 % 256) as u8;
        Ok(Frame {
            rgba: [c, 255 - c, 128, 255].repeat((cw * ch) as usize),
            w: cw,
            h: ch,
        })
    }
    fn focus(&self, w: &Win) -> Result<(), String> {
        if self.stubborn.lock().unwrap().contains(&w.id) {
            return Ok(());
        }
        let mut g = self.wins.lock().unwrap();
        if let Some(i) = g.iter().position(|x| x.id == w.id) {
            let x = g.remove(i);
            g.insert(0, x);
        }
        *self.front.lock().unwrap() = Some(w.id);
        Ok(())
    }
    fn hit(&self, x: i32, y: i32) -> Option<u64> {
        self.wins
            .lock()
            .unwrap()
            .iter()
            .find(|w| {
                !w.minimized && x >= w.x && y >= w.y && x < w.x + w.w as i32 && y < w.y + w.h as i32
            })
            .map(|w| w.id)
    }
    fn foreground(&self) -> Option<u64> {
        *self.front.lock().unwrap()
    }
    fn cursor(&self) -> Option<(i32, i32)> {
        Some(*self.pointer.lock().unwrap())
    }
    fn send(&self, input: &Input) -> Result<(), String> {
        self.sent.lock().unwrap().push(input.clone());
        Ok(())
    }
    fn elevated(&self, w: &Win) -> bool {
        self.elevated.lock().unwrap().contains(&w.id)
    }
    fn elements(&self, _w: &Win) -> Result<Vec<Element>, String> {
        Ok(self.elements.lock().unwrap().clone())
    }
    fn focused_is_password(&self) -> bool {
        self.password.load(Ordering::SeqCst)
    }
    fn locked(&self) -> bool {
        self.locked.load(Ordering::SeqCst)
    }
    fn press(&self, _w: &Win, el: &Element) -> Result<bool, String> {
        if !self.pressable.lock().unwrap().contains(&el.name) {
            return Ok(false);
        }
        self.pressed.lock().unwrap().push(el.name.clone());
        Ok(true)
    }
}
