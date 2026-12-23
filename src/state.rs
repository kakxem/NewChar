use crate::config::Config;
use std::time::{Duration, Instant};

// Linux evdev keycodes
pub const KEY_ESC: u32 = 1;
pub const KEY_1: u32 = 2;
pub const KEY_9: u32 = 10;
pub const KEY_BACKSPACE: u32 = 14;
pub const KEY_ENTER: u32 = 28;
pub const KEY_SPACE: u32 = 57;
pub const KEY_KP7: u32 = 71;
pub const KEY_KP8: u32 = 72;
pub const KEY_KP9: u32 = 73;
pub const KEY_KP4: u32 = 75;
pub const KEY_KP5: u32 = 76;
pub const KEY_KP6: u32 = 77;
pub const KEY_KP1: u32 = 79;
pub const KEY_KP2: u32 = 80;
pub const KEY_KP3: u32 = 81;
pub const KEY_KPENTER: u32 = 96;
pub const KEY_UP: u32 = 103;
pub const KEY_DOWN: u32 = 108;
pub const KEY_LEFT: u32 = 105;
pub const KEY_RIGHT: u32 = 106;

pub fn keycode_to_digit(key: u32) -> Option<usize> {
    match key {
        KEY_1..=KEY_9 => Some((key - KEY_1 + 1) as usize),
        KEY_KP1 => Some(1),
        KEY_KP2 => Some(2),
        KEY_KP3 => Some(3),
        KEY_KP4 => Some(4),
        KEY_KP5 => Some(5),
        KEY_KP6 => Some(6),
        KEY_KP7 => Some(7),
        KEY_KP8 => Some(8),
        KEY_KP9 => Some(9),
        _ => None,
    }
}

pub fn is_modifier_keycode(key: u32) -> bool {
    matches!(
        key,
        29 | 42 | 54 | 56 | 58 | 69 | 97 | 100 | 125 | 126 // Ctrl, Shift, Alt, Caps, NumLock, Meta
    )
}

#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    ForwardKey { time: u32, key: u32, pressed: bool },
    CommitText(String),
    ReplaceBase { time: u32, replacement: String },
    ShowPopup { variants: Vec<String>, selected: usize },
    HidePopup,
}

#[derive(Debug)]
enum Mode {
    Idle,
    Holding {
        keycode: u32,
        variants: Vec<String>,
        pressed_at: Instant,
    },
    Popup {
        trigger_keycode: u32,
        variants: Vec<String>,
        selected: usize,
    },
}

pub struct StateMachine {
    mode: Mode,
    hold_duration: Duration,
    auto_commit_single: bool,
}

impl StateMachine {
    pub fn new(config: &Config) -> Self {
        Self {
            mode: Mode::Idle,
            hold_duration: config.hold_duration(),
            auto_commit_single: config.general.auto_commit_single,
        }
    }

    pub fn reset(&mut self) -> Vec<Action> {
        let was_popup = matches!(self.mode, Mode::Popup { .. });
        self.mode = Mode::Idle;
        if was_popup {
            vec![Action::HidePopup]
        } else {
            Vec::new()
        }
    }

    pub fn poll_timeout_ms(&self, now: Instant) -> i32 {
        match &self.mode {
            Mode::Holding { pressed_at, .. } => {
                let elapsed = now.saturating_duration_since(*pressed_at);
                if elapsed >= self.hold_duration {
                    0
                } else {
                    (self.hold_duration - elapsed).as_millis().max(1) as i32
                }
            }
            _ => -1,
        }
    }

    pub fn check_timer(&mut self, now: Instant, last_time: u32) -> Vec<Action> {
        let expired = matches!(
            &self.mode,
            Mode::Holding { pressed_at, .. }
                if now.saturating_duration_since(*pressed_at) >= self.hold_duration
        );
        if !expired {
            return Vec::new();
        }

        let Mode::Holding {
            keycode, variants, ..
        } = std::mem::replace(&mut self.mode, Mode::Idle)
        else {
            unreachable!()
        };

        if self.auto_commit_single && variants.len() == 1 {
            return vec![Action::ReplaceBase {
                time: last_time,
                replacement: variants[0].clone(),
            }];
        }

        let actions = vec![Action::ShowPopup {
            variants: variants.clone(),
            selected: 0,
        }];
        self.mode = Mode::Popup {
            trigger_keycode: keycode,
            variants,
            selected: 0,
        };
        actions
    }

    pub fn handle_key(
        &mut self,
        time: u32,
        key: u32,
        pressed: bool,
        resolved_char: Option<char>,
        blocking_modifier: bool,
        config: &Config,
        now: Instant,
    ) -> Vec<Action> {
        let mut actions = self.check_timer(now, time);

        if is_modifier_keycode(key) {
            actions.push(Action::ForwardKey { time, key, pressed });
            return actions;
        }

        match std::mem::replace(&mut self.mode, Mode::Idle) {
            Mode::Idle => {
                if pressed && !blocking_modifier {
                    if let Some(ch) = resolved_char {
                        if let Some(variants) = config.variants_for(ch) {
                            actions.push(Action::CommitText(ch.to_string()));
                            self.mode = Mode::Holding {
                                keycode: key,
                                variants: variants.to_vec(),
                                pressed_at: now,
                            };
                            return actions;
                        }
                    }
                }
                actions.push(Action::ForwardKey { time, key, pressed });
                actions
            }

            Mode::Holding {
                keycode,
                variants,
                pressed_at,
            } => {
                if !pressed && key == keycode {
                    // Released before hold threshold -> base char already committed
                    actions
                } else if pressed && key == keycode {
                    // Ignore duplicate press while holding
                    self.mode = Mode::Holding {
                        keycode,
                        variants,
                        pressed_at,
                    };
                    actions
                } else if pressed {
                    // Another key pressed quickly -> base already committed, process new key
                    let mut next = self.handle_key(
                        time,
                        key,
                        pressed,
                        resolved_char,
                        blocking_modifier,
                        config,
                        now,
                    );
                    actions.append(&mut next);
                    actions
                } else {
                    // Release of some other key -> forward release, stay holding
                    actions.push(Action::ForwardKey { time, key, pressed });
                    self.mode = Mode::Holding {
                        keycode,
                        variants,
                        pressed_at,
                    };
                    actions
                }
            }

            Mode::Popup {
                trigger_keycode,
                variants,
                selected,
            } => {
                if !pressed {
                    // Keep popup open after releasing trigger key (macOS-style)
                    self.mode = Mode::Popup {
                        trigger_keycode,
                        variants,
                        selected,
                    };
                    return actions;
                }

                // Number selection: top row 1..9 OR numpad KP1..KP9 (Glove80 Layer 1)
                if let Some(digit) = keycode_to_digit(key) {
                    if digit >= 1 && digit <= variants.len() {
                        actions.push(Action::HidePopup);
                        actions.push(Action::ReplaceBase {
                            time,
                            replacement: variants[digit - 1].clone(),
                        });
                        return actions;
                    }
                }

                let count = variants.len();
                let grid = config.theme.layout.uses_numpad(count);
                let next = match key {
                    KEY_LEFT => Some((selected + count - 1) % count),
                    KEY_RIGHT => Some((selected + 1) % count),
                    KEY_UP | KEY_DOWN if grid => {
                        // Index 0 is at the bottom left. Wrap within the occupied column.
                        let col = selected % 3;
                        let rows = (count - col).div_ceil(3);
                        let step = if key == KEY_UP { 1 } else { rows - 1 };
                        Some(col + 3 * ((selected / 3 + step) % rows))
                    }
                    k if k == trigger_keycode => Some((selected + 1) % count),
                    _ => None,
                };
                if let Some(selected) = next {
                    actions.push(Action::ShowPopup {
                        variants: variants.clone(),
                        selected,
                    });
                    self.mode = Mode::Popup {
                        trigger_keycode,
                        variants,
                        selected,
                    };
                    return actions;
                }

                match key {
                    KEY_ENTER | KEY_KPENTER | KEY_SPACE => {
                        actions.push(Action::HidePopup);
                        actions.push(Action::ReplaceBase {
                            time,
                            replacement: variants[selected].clone(),
                        });
                    }
                    KEY_ESC => {
                        actions.push(Action::HidePopup);
                    }
                    _ => {
                        actions.push(Action::HidePopup);
                        actions.push(Action::ForwardKey { time, key, pressed });
                    }
                }
                actions
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_config() -> Config {
        let mut cfg = Config::default();
        cfg.expand_uppercase_variants();
        cfg
    }

    #[test]
    fn fast_tap_commits_without_popup() {
        let cfg = test_config();
        let mut sm = StateMachine::new(&cfg);
        let t0 = Instant::now();

        let a1 = sm.handle_key(1, 30, true, Some('a'), false, &cfg, t0);
        assert_eq!(a1, vec![Action::CommitText("a".into())]);

        let a2 = sm.handle_key(2, 30, false, Some('a'), false, &cfg, t0 + Duration::from_millis(50));
        assert!(a2.is_empty());
        assert_eq!(sm.poll_timeout_ms(t0 + Duration::from_millis(50)), -1);
    }

    #[test]
    fn hold_and_pick_with_numpad_kp2() {
        let cfg = test_config();
        let mut sm = StateMachine::new(&cfg);
        let t0 = Instant::now();

        sm.handle_key(1, 30, true, Some('a'), false, &cfg, t0);
        let show = sm.check_timer(t0 + Duration::from_millis(300), 2);
        assert!(matches!(show.as_slice(), [Action::ShowPopup { selected: 0, .. }]));

        // Release 'a' -> popup stays open
        let rel = sm.handle_key(3, 30, false, Some('a'), false, &cfg, t0 + Duration::from_millis(320));
        assert!(rel.is_empty());

        // Press Glove80 Num 2 (KEY_KP2 = 80) -> picks 'à'
        let pick = sm.handle_key(4, KEY_KP2, true, None, false, &cfg, t0 + Duration::from_millis(400));
        assert_eq!(
            pick,
            vec![
                Action::HidePopup,
                Action::ReplaceBase {
                    time: 4,
                    replacement: "à".into(),
                }
            ]
        );
    }

    #[test]
    fn vertical_arrows_wrap_within_occupied_numpad_columns() {
        let mut cfg = test_config();
        cfg.theme.layout = crate::config::PopupLayout::Numpad;
        let mut sm = StateMachine::new(&cfg);
        let now = Instant::now();
        sm.handle_key(1, 30, true, Some('a'), false, &cfg, now);
        sm.check_timer(now + Duration::from_millis(300), 2);

        // 'a' has eight variants, so the third column has only 3 and 6.
        for (key, digit) in [
            (KEY_UP, 4),
            (KEY_UP, 7),
            (KEY_UP, 1),
            (KEY_DOWN, 7),
            (KEY_DOWN, 4),
            (KEY_RIGHT, 5),
            (KEY_RIGHT, 6),
            (KEY_UP, 3),
            (KEY_DOWN, 6),
        ] {
            let actions = sm.handle_key(3, key, true, None, false, &cfg, now);
            assert!(matches!(
                actions.as_slice(),
                [Action::ShowPopup { selected, .. }] if *selected + 1 == digit
            ));
        }
    }

    #[test]
    fn auto_commit_single_variant() {
        let mut cfg = test_config();
        cfg.general.auto_commit_single = true;
        let mut sm = StateMachine::new(&cfg);
        let t0 = Instant::now();

        sm.handle_key(1, 53, true, Some('?'), false, &cfg, t0);
        let actions = sm.check_timer(t0 + Duration::from_millis(300), 2);
        assert_eq!(
            actions,
            vec![Action::ReplaceBase {
                time: 2,
                replacement: "¿".into(),
            }]
        );
    }

    #[test]
    fn ctrl_shortcut_is_never_intercepted() {
        let cfg = test_config();
        let mut sm = StateMachine::new(&cfg);
        let t0 = Instant::now();

        let actions = sm.handle_key(1, 30, true, Some('a'), true, &cfg, t0);
        assert_eq!(
            actions,
            vec![Action::ForwardKey {
                time: 1,
                key: 30,
                pressed: true,
            }]
        );
    }

    #[test]
    fn escape_cancels_and_keeps_base_char() {
        let cfg = test_config();
        let mut sm = StateMachine::new(&cfg);
        let t0 = Instant::now();

        sm.handle_key(1, 18, true, Some('e'), false, &cfg, t0);
        sm.check_timer(t0 + Duration::from_millis(300), 2);

        let esc = sm.handle_key(3, KEY_ESC, true, None, false, &cfg, t0 + Duration::from_millis(350));
        assert_eq!(esc, vec![Action::HidePopup]);
    }
}
