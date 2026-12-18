//! Experiment: a WinUI 3 window (windows-reactor) with the kinds of controls the
//! settings need. Run with `WATER_WINUI_PROBE=1 water.exe`.

use windows_reactor::*;

#[derive(Clone)]
enum Message {
    Toggled(bool),
    Slid(f64),
    Tab(String),
}

struct Probe {
    on: bool,
    minutes: f64,
    tab: String,
}

impl Component for Probe {
    type Input = ();
    type Message = Message;

    fn create(_input: &(), _context: &ComponentContext<Self>) -> Self {
        Self { on: true, minutes: 30.0, tab: "Settings".into() }
    }

    fn update(&mut self, message: Message, _context: &ComponentContext<Self>) {
        match message {
            Message::Toggled(on) => self.on = on,
            Message::Slid(minutes) => self.minutes = minutes,
            Message::Tab(tab) => self.tab = tab,
        }
    }

    fn view(&self, _input: &(), context: &mut ViewContext<Self>) -> View {
        let content = StackPanel::new().spacing(12.0).children((
            format!("Water probe: {} ({:.0} min)", self.tab, self.minutes),
            ToggleSwitch::new()
                .header("Start at login")
                .is_on(self.on)
                .on_toggled(context.callback(Message::Toggled)),
            Slider::new()
                .minimum(5.0)
                .maximum(180.0)
                .value(self.minutes)
                .on_value_changed(context.callback(Message::Slid)),
            Button::new().content("Send test notification"),
        ));
        context.window_frame("Water", content)
    }
}

pub fn run() {
    if let Err(err) = App::run_component::<Probe>(()) {
        crate::win_log(&format!("winui probe failed: {err:?}"));
    }
}
