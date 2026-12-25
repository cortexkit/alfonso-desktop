//! Per-window brain interaction and motion, sampled on the window's monotonic clock.

use std::collections::BTreeMap;
use std::f32::consts::PI;
use std::time::Duration;

use super::HealthWord;

const SHOW_TIME: Duration = Duration::from_millis(600);
const RETURN_TIME: Duration = Duration::from_millis(1200);
const RESET_TIME: Duration = Duration::from_millis(900);
const FADE_TIME_CONSTANT: Duration = Duration::from_millis(110);
// After six time constants, less than a quarter percent remains. Snap to the
// target so a part whose colour has settled no longer needs frames.
const FADE_TIME: Duration = Duration::from_millis(660);
const DRAG_THRESHOLD_PX: f32 = 4.0;
const DRAG_YAW_PER_PX: f32 = 0.008;
const DRAG_PITCH_PER_PX: f32 = 0.006;
const PITCH_LIMIT: f32 = 0.8;
const KEY_STEP: f32 = PI / 12.0;
const ATTENTION_GLOW: f32 = 0.72;

/// Orbit in radians, in the brain mesh's yaw and pitch axes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Angle {
    pub yaw: f32,
    pub pitch: f32,
}

impl Angle {
    pub const START: Self = Self::new(-1.08, 0.1);

    const fn new(yaw: f32, pitch: f32) -> Self {
        Self { yaw, pitch }
    }

    fn nearest_to(self, from: Self) -> Self {
        let delta = self.yaw - from.yaw;
        if delta.abs() <= PI {
            self
        } else {
            Self::new(from.yaw + delta.sin().atan2(delta.cos()), self.pitch)
        }
    }
}

fn view_of(module_id: &str) -> Angle {
    let (yaw, pitch) = match module_id {
        "prefrontal" => (-0.5, 0.15),
        "broca" => (-0.95, 0.05),
        "wernicke" => (-1.9, 0.05),
        "occipital" => (-2.45, 0.12),
        "fusiform" => (-1.45, -0.6),
        "cerebellum" => (-2.25, -0.12),
        "cingulate" | "callosum" => (-157.0 / 100.0, 0.3),
        "entorhinal" => (-1.2, -0.35),
        "engram" => (-1.4, -0.3),
        "colliculus" => (-2.0, -0.05),
        "synapse" => (-0.9, 0.15),
        "astrocyte" => (-1.75, 0.2),
        "subc" => (-1.4, -0.12),
        "aft" | "motor" => (-1.0, -0.2),
        "subc-mcp" => (-1.1, -0.25),
        "magic-context" | "inspect" => (-1.95, -0.2),
        "ckbus" | "nats-hub" | "nats-server" => (-1.45, -0.22),
        _ => (-1.3, 0.12),
    };
    Angle::new(yaw, pitch)
}

#[derive(Debug)]
struct Turn {
    from: Angle,
    to: Angle,
    started: Duration,
    duration: Duration,
}

impl Turn {
    fn fixed(angle: Angle) -> Self {
        Self {
            from: angle,
            to: angle,
            started: Duration::ZERO,
            duration: Duration::ZERO,
        }
    }

    fn animating(&self, now: Duration) -> bool {
        now.saturating_sub(self.started) < self.duration
    }

    fn sample(&self, now: Duration) -> Angle {
        if !self.animating(now) {
            return self.to;
        }
        let t = now
            .saturating_sub(self.started)
            .div_duration_f32(self.duration);
        let eased = if t < 0.5 {
            4.0 * t * t * t
        } else {
            1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
        };
        Angle::new(
            mix(self.from.yaw, self.to.yaw, eased),
            mix(self.from.pitch, self.to.pitch, eased),
        )
    }
}

fn mix(from: f32, to: f32, amount: f32) -> f32 {
    from + (to - from) * amount
}

/// An installed part's health and its palette colour, already in linear RGB.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PartStyle {
    pub health: HealthWord,
    pub colour: [f32; 3],
}

impl PartStyle {
    fn light(self, highlighted: bool) -> PartLight {
        let strength = if highlighted {
            1.0
        } else if matches!(self.health, HealthWord::Degraded | HealthWord::Failing) {
            ATTENTION_GLOW
        } else {
            0.0
        };
        PartLight {
            colour: self.colour,
            strength,
        }
    }
}

/// The renderer mixes this linear RGB colour into the part by `strength`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PartLight {
    pub colour: [f32; 3],
    pub strength: f32,
}

#[derive(Debug)]
struct Fade {
    from: PartLight,
    to: PartLight,
    started: Duration,
}

impl Fade {
    fn fixed(light: PartLight) -> Self {
        Self {
            from: light,
            to: light,
            started: Duration::ZERO,
        }
    }

    fn animating(&self, now: Duration) -> bool {
        self.from != self.to && now.saturating_sub(self.started) < FADE_TIME
    }

    fn sample(&self, now: Duration) -> PartLight {
        if !self.animating(now) {
            return self.to;
        }
        let t = now
            .saturating_sub(self.started)
            .div_duration_f32(FADE_TIME_CONSTANT);
        let eased = 1.0 - (-t).exp();
        PartLight {
            colour: std::array::from_fn(|i| mix(self.from.colour[i], self.to.colour[i], eased)),
            strength: mix(self.from.strength, self.to.strength, eased),
        }
    }

    fn aim(&mut self, to: PartLight, now: Duration, reduced_motion: bool) {
        if self.to == to {
            return;
        }
        let from = self.sample(now);
        *self = if reduced_motion || (from.strength == 0.0 && to.strength == 0.0) {
            Self::fixed(to)
        } else {
            Self {
                from,
                to,
                started: now,
            }
        };
    }
}

#[derive(Debug)]
struct Part {
    style: PartStyle,
    fade: Fade,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    List,
    Brain,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Input {
    Pointer,
    Focus,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Aim {
    Rest,
    Show(Angle),
    Hold,
}

#[derive(Debug)]
struct Press {
    at: [f32; 2],
    angle: Angle,
    dragged: bool,
}

impl Press {
    fn move_to(&mut self, position: [f32; 2]) -> Option<Angle> {
        let dx = position[0] - self.at[0];
        let dy = position[1] - self.at[1];
        self.dragged |= dx.hypot(dy) > DRAG_THRESHOLD_PX;
        self.dragged.then(|| {
            Angle::new(
                self.angle.yaw + dx * DRAG_YAW_PER_PX,
                clamp_pitch(self.angle.pitch + dy * DRAG_PITCH_PER_PX),
            )
        })
    }
}

fn clamp_pitch(pitch: f32) -> f32 {
    pitch.clamp(-PITCH_LIMIT, PITCH_LIMIT)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrow {
    Left,
    Right,
    Up,
    Down,
}

/// Everything the renderer needs for a frame. Sampling does not change the state.
#[derive(Debug)]
pub struct BrainSample<'a> {
    pub angle: Angle,
    pub highlighted: Option<&'a str>,
    /// Ask for another frame only while a turn or a visible fade is running.
    pub animating: bool,
    parts: &'a BTreeMap<String, Part>,
    now: Duration,
}

impl BrainSample<'_> {
    pub fn light(&self, module_id: &str) -> Option<PartLight> {
        self.parts.get(module_id).map(|p| p.fade.sample(self.now))
    }

    pub fn lights(&self) -> impl Iterator<Item = (&str, PartLight)> {
        self.parts
            .iter()
            .map(|(id, p)| (id.as_str(), p.fade.sample(self.now)))
    }
}

/// The motion of one window's brain. Times are elapsed from a single monotonic
/// origin supplied by the window; core never reads the clock or schedules a frame.
#[derive(Debug)]
pub struct BrainMotion {
    reduced_motion: bool,
    rest: Angle,
    turn: Turn,
    pointer: Option<(Place, String)>,
    focused: Option<String>,
    /// The module whose details are open: lit, and turned to, whenever the
    /// pointer and the keyboard rest on no module.
    opened: Option<String>,
    latest: Input,
    press: Option<Press>,
    parts: BTreeMap<String, Part>,
}

impl Default for BrainMotion {
    fn default() -> Self {
        Self {
            reduced_motion: false,
            rest: Angle::START,
            turn: Turn::fixed(Angle::START),
            pointer: None,
            focused: None,
            opened: None,
            latest: Input::Pointer,
            press: None,
            parts: BTreeMap::new(),
        }
    }
}

impl BrainMotion {
    pub fn sample(&self, now: Duration) -> BrainSample<'_> {
        let highlighted = self
            .lit()
            .map(|(_, id)| id)
            .filter(|id| self.parts.contains_key(*id));
        BrainSample {
            angle: self.turn.sample(now),
            highlighted,
            animating: self.turn.animating(now)
                || self.parts.values().any(|p| p.fade.animating(now)),
            parts: &self.parts,
            now,
        }
    }

    pub fn rest_angle(&self) -> Angle {
        self.rest
    }

    /// Pass Rune's system reduced-motion setting here (false if not reported).
    pub fn set_reduced_motion(&mut self, reduced: bool) {
        if self.reduced_motion == reduced {
            return;
        }
        self.reduced_motion = reduced;
        if reduced {
            self.turn = Turn::fixed(self.turn.to);
            for part in self.parts.values_mut() {
                part.fade = Fade::fixed(part.fade.to);
            }
        }
    }

    /// Replace the installed part roster with palette colours and health. New
    /// parts have no previous shown light; unchanged targets keep their fades.
    pub fn set_parts<'a>(
        &mut self,
        parts: impl IntoIterator<Item = (&'a str, PartStyle)>,
        now: Duration,
    ) {
        let previous = self.aim();
        let parts: BTreeMap<_, _> = parts.into_iter().collect();
        self.parts.retain(|id, _| parts.contains_key(id.as_str()));
        if self
            .pointer
            .as_ref()
            .is_some_and(|(place, id)| *place == Place::Brain && !parts.contains_key(id.as_str()))
        {
            self.pointer = None;
        }
        let active = self.lit().map(|(_, id)| id.to_owned());
        for (id, style) in parts {
            if let Some(part) = self.parts.get_mut(id) {
                part.style = style;
            } else {
                let light = style.light(active.as_deref() == Some(id));
                self.parts.insert(
                    id.to_owned(),
                    Part {
                        style,
                        fade: Fade::fixed(light),
                    },
                );
            }
        }
        self.apply_attention(previous, now);
    }

    pub fn point_at_list(&mut self, module_id: Option<&str>, now: Duration) {
        self.point(Place::List, module_id, now);
    }

    pub fn point_at_brain(&mut self, picked: Option<&str>, now: Duration) {
        if self.press.is_none() {
            self.point(
                Place::Brain,
                picked.filter(|id| self.parts.contains_key(*id)),
                now,
            );
        }
    }

    /// `None` releases list focus without disturbing the current pointer hit.
    pub fn focus_list(&mut self, module_id: Option<&str>, now: Duration) {
        let previous = self.aim();
        if self.focused.as_deref() != module_id {
            self.focused = module_id.map(str::to_owned);
        }
        if module_id.is_some() {
            self.latest = Input::Focus;
        }
        self.apply_attention(previous, now);
    }

    /// The module whose details the window opened, or none once they close.
    /// It lights, and the brain turns to show it, as pointing at it from the
    /// list does; the pointer or the keyboard on another module lights that
    /// one instead, and leaving it comes back to the opened one.
    pub fn open(&mut self, module_id: Option<&str>, now: Duration) {
        if self.opened.as_deref() == module_id {
            return;
        }
        let previous = self.aim();
        self.opened = module_id.map(str::to_owned);
        self.attend(previous, now, true);
    }

    pub fn pointer_down(&mut self, position: [f32; 2], now: Duration) {
        self.press = Some(Press {
            at: position,
            angle: self.turn.sample(now),
            dragged: false,
        });
    }

    pub fn pointer_move(&mut self, position: [f32; 2]) {
        if let Some(angle) = self
            .press
            .as_mut()
            .and_then(|press| press.move_to(position))
        {
            self.set_rest(angle);
        }
    }

    /// Use Rune's double-click recognition. A single release returns the hit
    /// to open, but even a release back at the press point cannot undo a drag.
    pub fn pointer_up<'a>(
        &mut self,
        position: [f32; 2],
        picked: Option<&'a str>,
        double_click: bool,
        now: Duration,
    ) -> Option<&'a str> {
        self.pointer_move(position);
        if self.press.take()?.dragged {
            return None;
        }
        if double_click {
            self.reset(now);
            None
        } else {
            picked.filter(|id| self.parts.contains_key(*id))
        }
    }

    pub fn pointer_cancel(&mut self) {
        self.press = None;
    }

    /// The caller invokes this for Shift+arrow. Returns whether the list had focus.
    pub fn shift_arrow(&mut self, arrow: Arrow) -> bool {
        if self.focused.is_none() {
            return false;
        }
        let Angle { yaw, pitch } = self.rest;
        let angle = match arrow {
            Arrow::Left => Angle::new(yaw - KEY_STEP, pitch),
            Arrow::Right => Angle::new(yaw + KEY_STEP, pitch),
            Arrow::Up => Angle::new(yaw, clamp_pitch(pitch - KEY_STEP)),
            Arrow::Down => Angle::new(yaw, clamp_pitch(pitch + KEY_STEP)),
        };
        if angle != self.rest {
            self.set_rest(angle);
        }
        true
    }

    /// The caller invokes this for R. Returns whether the list had focus.
    pub fn reset_from_list(&mut self, now: Duration) -> bool {
        if self.focused.is_none() {
            return false;
        }
        self.reset(now);
        true
    }

    fn set_rest(&mut self, angle: Angle) {
        self.rest = angle;
        self.turn = Turn::fixed(angle);
    }

    fn reset(&mut self, now: Duration) {
        self.rest = Angle::START;
        self.turn_to(self.rest, RESET_TIME, now);
    }

    fn point(&mut self, place: Place, module_id: Option<&str>, now: Duration) {
        let previous = self.aim();
        if let Some(id) = module_id {
            if self
                .pointer
                .as_ref()
                .map(|(place, id)| (*place, id.as_str()))
                != Some((place, id))
            {
                self.pointer = Some((place, id.to_owned()));
            }
            self.latest = Input::Pointer;
        } else if self
            .pointer
            .as_ref()
            .is_some_and(|(current, _)| *current == place)
        {
            self.pointer = None;
        }
        self.apply_attention(previous, now);
    }

    fn active_input<'a>(
        pointer: Option<&'a (Place, String)>,
        focused: Option<&'a str>,
        latest: Input,
    ) -> Option<(Place, &'a str)> {
        let pointer = pointer.map(|(place, id)| (*place, id.as_str()));
        let focus = focused.map(|id| (Place::List, id));
        match latest {
            Input::Pointer => pointer.or(focus),
            Input::Focus => focus.or(pointer),
        }
    }

    fn active(&self) -> Option<(Place, &str)> {
        Self::active_input(self.pointer.as_ref(), self.focused.as_deref(), self.latest)
    }

    /// What is lit: the module the pointer or the keyboard is on, or else
    /// the one whose details are open, which the brain shows as the list
    /// shows it.
    fn lit(&self) -> Option<(Place, &str)> {
        self.active()
            .or_else(|| self.opened.as_deref().map(|id| (Place::List, id)))
    }

    fn aim(&self) -> Aim {
        match self.lit().filter(|(_, id)| self.parts.contains_key(*id)) {
            Some((Place::Brain, _)) => Aim::Hold,
            Some((Place::List, id)) => Aim::Show(view_of(id)),
            None => Aim::Rest,
        }
    }

    fn apply_attention(&mut self, previous: Aim, now: Duration) {
        self.attend(previous, now, false);
    }

    /// Turns the brain to what is lit now and fades each part to its light.
    /// Opening a module's details turns to it as quickly as pointing does;
    /// coming back to it once the pointer or the keyboard leaves another
    /// module takes as long as coming back to rest.
    fn attend(&mut self, previous: Aim, now: Duration, opening: bool) {
        let next = self.aim();
        if next != previous && !self.press.as_ref().is_some_and(|press| press.dragged) {
            match next {
                Aim::Hold => self.turn = Turn::fixed(self.turn.sample(now)),
                Aim::Show(angle) if self.active().is_none() && !opening => {
                    self.turn_to(angle, RETURN_TIME, now)
                }
                Aim::Show(angle) => self.turn_to(angle, SHOW_TIME, now),
                Aim::Rest => self.turn_to(self.rest, RETURN_TIME, now),
            }
        }
        let lit = self.lit().map(|(_, id)| id.to_owned());
        for (id, part) in &mut self.parts {
            let target = part.style.light(lit.as_deref() == Some(id.as_str()));
            part.fade.aim(target, now, self.reduced_motion);
        }
    }

    fn turn_to(&mut self, angle: Angle, duration: Duration, now: Duration) {
        if self.reduced_motion {
            self.turn = Turn::fixed(angle);
            return;
        }
        let from = self.turn.sample(now);
        let to = angle.nearest_to(from);
        self.turn = if from == to {
            Turn::fixed(to)
        } else {
            Turn {
                from,
                to,
                started: now,
                duration,
            }
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEALTHY: PartStyle = PartStyle {
        colour: [0.1, 0.6, 0.2],
        health: HealthWord::Healthy,
    };
    const DEGRADED: PartStyle = PartStyle {
        colour: [0.8, 0.3, 0.02],
        health: HealthWord::Degraded,
    };
    const FAILING: PartStyle = PartStyle {
        colour: [0.9, 0.02, 0.1],
        health: HealthWord::Failing,
    };

    fn ms(time: u64) -> Duration {
        Duration::from_millis(time)
    }

    fn brain() -> BrainMotion {
        let mut brain = BrainMotion::default();
        brain.set_parts([("occipital", HEALTHY), ("broca", DEGRADED)], ms(0));
        brain
    }

    fn near(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() < 0.00001,
            "got {actual}, expected {expected}"
        );
    }

    #[test]
    fn pointing_from_list_uses_cubic_easing_for_the_600_ms_turn_and_1200_ms_return() {
        let mut brain = brain();
        brain.point_at_list(Some("occipital"), ms(0));
        let start = brain.sample(ms(0));
        assert_eq!(start.angle, Angle::START);
        assert_eq!(start.highlighted, Some("occipital"));
        assert!(start.animating);
        near(brain.sample(ms(150)).angle.yaw, -1.165625);
        near(brain.sample(ms(450)).angle.yaw, -2.364375);
        assert!(brain.turn.animating(ms(599)));
        assert_eq!(brain.sample(ms(600)).angle, Angle::new(-2.45, 0.12));
        assert!(!brain.turn.animating(ms(600)));

        brain.point_at_list(None, ms(660));
        near(brain.sample(ms(960)).angle.yaw, -2.364375);
        near(brain.sample(ms(1560)).angle.yaw, -1.165625);
        assert!(brain.sample(ms(1859)).animating);
        let still = brain.sample(ms(1860));
        assert_eq!(still.angle, Angle::START);
        assert_eq!(still.highlighted, None);
        assert!(!still.animating);
    }

    #[test]
    fn brain_hit_freezes_a_focus_turn_and_leaving_resumes_it() {
        let mut brain = brain();
        brain.focus_list(Some("occipital"), ms(0));
        let shown = brain.sample(ms(150)).angle;
        near(shown.yaw, -1.165625);
        brain.point_at_brain(Some("broca"), ms(150));
        let hit = brain.sample(ms(810));
        assert_eq!(hit.highlighted, Some("broca"));
        assert_eq!(hit.angle, shown);
        assert_eq!(hit.light("broca").unwrap().strength, 1.0);
        assert_eq!(hit.light("occipital").unwrap().strength, 0.0);
        assert!(!hit.animating);

        brain.point_at_brain(None, ms(810));
        let resumed = brain.sample(ms(810));
        assert_eq!(resumed.highlighted, Some("occipital"));
        assert_eq!(resumed.angle, shown);
        assert!(resumed.animating);
        assert_eq!(brain.sample(ms(1410)).angle, Angle::new(-2.45, 0.12));
    }

    #[test]
    fn the_opened_module_is_lit_and_shown_until_another_is_pointed_at() {
        let mut brain = brain();
        brain.open(Some("occipital"), ms(0));
        assert_eq!(brain.sample(ms(0)).highlighted, Some("occipital"));
        assert_eq!(
            brain.sample(ms(600)).angle,
            Angle::new(-2.45, 0.12),
            "opening turns to it as quickly as pointing does"
        );
        assert_eq!(
            brain.sample(ms(660)).light("occipital").unwrap().strength,
            1.0
        );

        // The pointer on another row lights that row's part instead.
        brain.point_at_list(Some("broca"), ms(1000));
        let other = brain.sample(ms(1660));
        assert_eq!(other.highlighted, Some("broca"));
        assert_eq!(other.angle, Angle::new(-0.95, 0.05));
        assert_eq!(other.light("broca").unwrap().strength, 1.0);
        assert_eq!(other.light("occipital").unwrap().strength, 0.0);

        // Leaving it comes back to the opened one, as slowly as to rest.
        brain.point_at_list(None, ms(2000));
        assert_eq!(brain.sample(ms(2000)).highlighted, Some("occipital"));
        assert!(brain.sample(ms(3199)).animating);
        let back = brain.sample(ms(3200));
        assert_eq!(back.angle, Angle::new(-2.45, 0.12));
        assert_eq!(back.light("occipital").unwrap().strength, 1.0);
        assert_eq!(back.light("broca").unwrap().strength, ATTENTION_GLOW);

        // The keyboard on another row lights it too, and closing goes home.
        brain.focus_list(Some("broca"), ms(4000));
        assert_eq!(brain.sample(ms(4000)).highlighted, Some("broca"));
        brain.focus_list(None, ms(5000));
        assert_eq!(brain.sample(ms(5000)).highlighted, Some("occipital"));
        brain.open(None, ms(7000));
        assert_eq!(brain.sample(ms(7000)).highlighted, None);
        assert_eq!(brain.sample(ms(8200)).angle, Angle::START);
        assert_eq!(
            brain.sample(ms(8200)).light("occipital").unwrap().strength,
            0.0
        );
    }

    #[test]
    fn later_focus_wins_over_the_brain_and_both_leaving_returns_home() {
        let mut brain = brain();
        brain.point_at_brain(Some("broca"), ms(0));
        assert_eq!(brain.sample(ms(660)).angle, Angle::START);
        assert_eq!(brain.sample(ms(660)).highlighted, Some("broca"));
        brain.focus_list(Some("occipital"), ms(660));
        assert_eq!(brain.sample(ms(1260)).angle, Angle::new(-2.45, 0.12));
        assert_eq!(brain.sample(ms(1260)).highlighted, Some("occipital"));

        brain.focus_list(None, ms(1320));
        assert_eq!(brain.sample(ms(1980)).angle, Angle::new(-2.45, 0.12));
        assert_eq!(brain.sample(ms(1980)).highlighted, Some("broca"));
        brain.point_at_brain(None, ms(1980));
        assert_eq!(brain.sample(ms(1980)).highlighted, None);
        assert!(brain.sample(ms(3179)).animating);
        assert_eq!(brain.sample(ms(3180)).angle, Angle::START);
        assert!(!brain.sample(ms(3180)).animating);
    }

    #[test]
    fn pointer_and_focus_precedence_changes_even_over_the_same_module() {
        let mut brain = brain();
        brain.set_reduced_motion(true);
        brain.point_at_brain(Some("broca"), ms(0));
        brain.focus_list(Some("occipital"), ms(1));
        brain.point_at_brain(Some("broca"), ms(2));
        assert_eq!(brain.sample(ms(2)).highlighted, Some("broca"));
        assert_eq!(brain.sample(ms(2)).angle, Angle::new(-2.45, 0.12));
        brain.point_at_list(Some("broca"), ms(3));
        brain.point_at_brain(None, ms(4));
        assert_eq!(brain.sample(ms(4)).highlighted, Some("broca"));
        assert_eq!(brain.sample(ms(4)).angle, Angle::new(-0.95, 0.05));
    }

    #[test]
    fn exactly_4_px_clicks_but_more_is_a_drag_even_if_the_pointer_comes_back() {
        let mut brain = brain();
        brain.pointer_down([10.0, 10.0], ms(0));
        brain.pointer_move([14.0, 10.0]);
        assert_eq!(
            brain.pointer_up([14.0, 10.0], Some("broca"), false, ms(1)),
            Some("broca")
        );
        assert_eq!(brain.rest_angle(), Angle::START);

        brain.pointer_down([10.0, 10.0], ms(2));
        brain.pointer_move([13.0, 13.0]);
        let dragged = brain.sample(ms(2));
        near(dragged.angle.yaw, -1.056);
        near(dragged.angle.pitch, 0.118);
        assert_eq!(dragged.angle, brain.rest_angle());
        assert!(!dragged.animating);
        assert_eq!(
            brain.pointer_up([10.0, 10.0], Some("broca"), true, ms(3)),
            None
        );
        assert_eq!(brain.rest_angle(), Angle::START);

        brain.pointer_down([0.0, 0.0], ms(4));
        assert_eq!(
            brain.pointer_up([60.0, 200.0], Some("broca"), false, ms(5)),
            None
        );
        near(brain.rest_angle().yaw, -0.6);
        assert_eq!(brain.rest_angle().pitch, 0.8);
    }

    #[test]
    fn double_click_resets_the_rest_and_does_not_open_details_again() {
        let mut brain = brain();
        brain.pointer_down([0.0, 0.0], ms(0));
        brain.pointer_move([20.0, 0.0]);
        assert_eq!(
            brain.pointer_up([20.0, 0.0], Some("broca"), false, ms(1)),
            None
        );
        near(brain.rest_angle().yaw, -0.92);

        brain.point_at_list(Some("occipital"), ms(2));
        brain.point_at_list(None, ms(662));
        near(brain.sample(ms(1862)).angle.yaw, -0.92);
        brain.pointer_down([0.0, 0.0], ms(1863));
        assert_eq!(
            brain.pointer_up([0.0, 0.0], Some("broca"), true, ms(1864)),
            None
        );
        assert_eq!(brain.rest_angle(), Angle::START);
        assert!(brain.sample(ms(2763)).animating);
        assert_eq!(brain.sample(ms(2764)).angle, Angle::START);
        assert!(!brain.sample(ms(2764)).animating);
    }

    #[test]
    fn shift_arrows_and_r_require_focus_and_keep_the_new_rest() {
        let mut brain = brain();
        assert!(!brain.shift_arrow(Arrow::Right));
        assert!(!brain.reset_from_list(ms(0)));
        brain.focus_list(Some("occipital"), ms(0));
        assert!(brain.shift_arrow(Arrow::Right));
        let rest = brain.rest_angle();
        near(rest.yaw.to_degrees(), Angle::START.yaw.to_degrees() + 15.0);
        assert_eq!(brain.sample(ms(0)).angle, rest);
        assert!(brain.shift_arrow(Arrow::Up));
        near(
            brain.rest_angle().pitch.to_degrees(),
            Angle::START.pitch.to_degrees() - 15.0,
        );
        brain.focus_list(None, ms(1));
        assert_eq!(brain.sample(ms(1201)).angle, brain.rest_angle());

        brain.focus_list(Some("occipital"), ms(1201));
        for _ in 0..5 {
            assert!(brain.shift_arrow(Arrow::Down));
        }
        assert_eq!(brain.rest_angle().pitch, 0.8);
        assert_eq!(brain.sample(ms(1201)).angle, brain.rest_angle());
        assert!(brain.shift_arrow(Arrow::Left));
        near(brain.rest_angle().yaw, -1.08);
        assert!(brain.reset_from_list(ms(1202)));
        assert_eq!(brain.rest_angle(), Angle::START);
        assert!(brain.sample(ms(2101)).animating);
        assert_eq!(brain.sample(ms(2102)).angle, Angle::START);
        assert!(!brain.sample(ms(2102)).animating);
    }

    #[test]
    fn turns_take_the_shorter_way_around_after_manual_rotation() {
        let mut brain = brain();
        brain.pointer_down([0.0, 0.0], ms(0));
        brain.pointer_up([700.0, 0.0], None, false, ms(0));
        near(brain.rest_angle().yaw, 4.52);
        brain.point_at_list(Some("occipital"), ms(0));
        near(brain.sample(ms(300)).angle.yaw, 4.176593);
        near(brain.sample(ms(600)).angle.yaw, 3.833185);
        brain.point_at_list(None, ms(660));
        near(brain.sample(ms(1860)).angle.yaw, 4.52);
    }

    #[test]
    fn linear_light_fade_uses_the_110_ms_exponential_and_stops_at_660_ms() {
        let mut brain = brain();
        assert!(!brain.sample(ms(0)).animating);
        brain.set_parts([("occipital", HEALTHY), ("broca", FAILING)], ms(10));
        assert_eq!(
            brain.sample(ms(10)).light("broca").unwrap().colour,
            DEGRADED.colour
        );
        let light = brain.sample(ms(120)).light("broca").unwrap();
        near(light.colour[0], 0.863212);
        near(light.colour[1], 0.123006);
        near(light.colour[2], 0.070570);
        near(light.strength, 0.72);
        assert!(brain.sample(ms(669)).animating);
        assert_ne!(
            brain.sample(ms(669)).light("broca").unwrap().colour,
            FAILING.colour
        );
        let settled = brain.sample(ms(670));
        assert_eq!(settled.light("broca").unwrap().colour, FAILING.colour);
        assert!(!settled.animating);
    }

    #[test]
    fn interrupting_a_fade_keeps_the_shown_colour_and_strength_without_a_jump() {
        let mut brain = brain();
        brain.point_at_brain(Some("occipital"), ms(0));
        let shown = brain.sample(ms(110)).light("occipital").unwrap();
        near(shown.strength, 0.632121);
        brain.set_parts([("occipital", FAILING), ("broca", DEGRADED)], ms(110));
        assert_eq!(brain.sample(ms(110)).light("occipital"), Some(shown));
        let shown = brain.sample(ms(220)).light("occipital").unwrap();
        near(shown.colour[0], 0.605696);
        near(shown.strength, 0.864665);
        brain.point_at_brain(None, ms(220));
        assert_eq!(brain.sample(ms(220)).light("occipital"), Some(shown));
        assert!(brain.sample(ms(879)).animating);
        let settled = brain.sample(ms(880));
        assert_eq!(
            settled.light("occipital"),
            Some(PartLight {
                colour: FAILING.colour,
                strength: 0.72
            })
        );
        assert!(!settled.animating);
    }

    #[test]
    fn unchanged_and_invisible_lights_do_not_ask_for_frames_at_rest() {
        let mut brain = brain();
        let parts = [("occipital", HEALTHY), ("broca", DEGRADED)];
        brain.set_parts(parts, ms(200));
        assert!(!brain.sample(ms(200)).animating);
        brain.point_at_brain(Some("occipital"), ms(201));
        brain.set_parts(parts, ms(300));
        assert!(brain.sample(ms(860)).animating);
        assert!(!brain.sample(ms(861)).animating);
        brain.point_at_brain(None, ms(862));
        let unlit = PartStyle {
            colour: [0.2, 0.2, 0.2],
            health: HealthWord::NotReported,
        };
        brain.set_parts([("occipital", unlit), ("broca", DEGRADED)], ms(1522));
        assert_eq!(
            brain.sample(ms(1522)).light("occipital").unwrap().colour,
            unlit.colour
        );
        assert!(!brain.sample(ms(1522)).animating);
        assert!(!brain.sample(ms(100_000)).animating);
    }

    #[test]
    fn reduced_motion_finishes_active_tracks_and_applies_new_targets_at_once() {
        let mut brain = brain();
        brain.focus_list(Some("occipital"), ms(0));
        assert!(brain.sample(ms(100)).animating);
        brain.set_reduced_motion(true);
        let still = brain.sample(ms(100));
        assert_eq!(still.angle, Angle::new(-2.45, 0.12));
        assert_eq!(still.light("occipital").unwrap().strength, 1.0);
        assert!(!still.animating);

        brain.set_parts([("occipital", FAILING), ("broca", DEGRADED)], ms(110));
        assert_eq!(
            brain.sample(ms(110)).light("occipital").unwrap().colour,
            FAILING.colour
        );
        brain.point_at_brain(Some("broca"), ms(120));
        let hit = brain.sample(ms(120));
        assert_eq!(hit.angle, Angle::new(-2.45, 0.12));
        assert_eq!(hit.highlighted, Some("broca"));
        assert_eq!(hit.light("broca").unwrap().strength, 1.0);
        assert!(!hit.animating);
        brain.focus_list(None, ms(130));
        brain.point_at_brain(None, ms(130));
        assert_eq!(brain.sample(ms(130)).angle, Angle::START);
        assert!(!brain.sample(ms(130)).animating);
        brain.point_at_list(Some("broca"), ms(140));
        assert_eq!(brain.sample(ms(140)).angle, Angle::new(-0.95, 0.05));
        assert!(!brain.sample(ms(140)).animating);

        brain.set_reduced_motion(false);
        assert!(!brain.sample(ms(140)).animating);
        brain.point_at_list(None, ms(150));
        assert!(brain.sample(ms(150)).animating);
    }

    #[test]
    fn only_a_registered_part_can_be_lit_or_opened_from_the_brain() {
        let mut brain = brain();
        brain.point_at_brain(Some("shell"), ms(0));
        assert_eq!(brain.sample(ms(0)).highlighted, None);
        brain.pointer_down([0.0, 0.0], ms(0));
        assert_eq!(
            brain.pointer_up([0.0, 0.0], Some("shell"), false, ms(1)),
            None
        );

        brain.point_at_brain(Some("broca"), ms(2));
        brain.set_parts([("occipital", HEALTHY)], ms(3));
        let sample = brain.sample(ms(3));
        assert_eq!(sample.highlighted, None);
        assert_eq!(
            sample.lights().map(|(id, _)| id).collect::<Vec<_>>(),
            ["occipital"]
        );
        assert!(!sample.animating);
    }
}
