//! Lighting of the dock's light ring and of the mouse: what each should show right now,
//! sending it, and remembering what was sent so commands only go out when something changed.
//!
//! While Halo Dock controls a device, the lighting it shows is never written to the device's
//! flash. Instead the flash holds "off", written once per run: whenever the device loses what
//! was sent (the dock is power-cycled when the computer sleeps, the mouse is switched off)
//! it goes dark rather than back to some old effect, and Halo Dock lights it again when it
//! is back.

use crate::Result;
use crate::color::{self, Rgb};
use crate::config::{Config, DockMode, EffectKind, MouseLightConfig, ZoneLight};
use crate::device::Zone;
use crate::protocol::{self, Effect, LED_ALL, TID_DOCK, TID_MOUSE};
use crate::transport::Transport;

pub trait LightTarget: Clone + PartialEq {
    /// Targets that follow the battery level are re-sent on every reading; others only when
    /// they change or the device may have lost them.
    fn is_volatile(&self) -> bool;
}

/// What the mouse lighting should be.
#[derive(Debug, Clone, PartialEq)]
pub enum MouseTarget {
    /// The effects chosen in the settings.
    Chosen(MouseLightConfig),
    /// Lights off to save the battery.
    Off,
    /// The battery level as a colour of the dock's scheme, at this brightness (percent).
    Level(Rgb, u8),
}

impl LightTarget for MouseTarget {
    fn is_volatile(&self) -> bool {
        !matches!(self, MouseTarget::Chosen(_))
    }
}

/// What the dock's light ring should be.
#[derive(Debug, Clone, PartialEq)]
pub enum DockTarget {
    /// LED values for the battery level (or a previewed level).
    Level(Rgb),
    /// The effect chosen in the settings.
    Chosen(ZoneLight),
}

impl LightTarget for DockTarget {
    fn is_volatile(&self) -> bool {
        matches!(self, DockTarget::Level(_))
    }
}

/// `None` when Halo Dock leaves the mouse lighting alone.
pub fn mouse_target(config: &Config, percent: u8, charging: bool) -> Option<MouseTarget> {
    let m = &config.mouse_light;
    if !m.enabled {
        return None;
    }
    Some(
        if m.low_battery_off && percent < m.low_battery_below && !charging {
            MouseTarget::Off
        } else if m.follow_battery {
            MouseTarget::Level(config.light.color(percent), m.all.brightness)
        } else {
            MouseTarget::Chosen(m.clone())
        },
    )
}

/// `None` when Halo Dock leaves the dock lighting alone, or has nothing to show (battery mode
/// with the mouse off). `previewing` is a level the settings page asked to show.
pub fn dock_target(
    config: &Config,
    percent: Option<u8>,
    previewing: Option<u8>,
) -> Option<DockTarget> {
    if !config.dock_light_sync {
        return None;
    }
    match (previewing, config.dock_mode) {
        (Some(p), _) => Some(DockTarget::Level(config.light.dock_color(p))),
        (None, DockMode::Battery) => percent.map(|p| DockTarget::Level(config.light.dock_color(p))),
        (None, DockMode::Effect) => Some(DockTarget::Chosen(config.dock_effect)),
    }
}

/// The hardware effect for a zone's settings. Colours are gamma-corrected for the LEDs, like
/// the dock's battery colours (see `Rgb::to_led`).
fn effect(z: &ZoneLight) -> Effect {
    let c = z.color.to_led(100).0;
    match z.effect {
        EffectKind::Off => Effect::Off,
        EffectKind::Static => Effect::Static(c),
        EffectKind::Breathing => Effect::Breathing(c),
        EffectKind::BreathingDual => Effect::BreathingDual(c, z.color2.to_led(100).0),
        EffectKind::BreathingRandom => Effect::BreathingRandom,
        EffectKind::Spectrum => Effect::Spectrum,
        EffectKind::Reactive => Effect::Reactive {
            speed: z.speed,
            color: c,
        },
    }
}

/// The (LED, brightness percent, effect) commands for a mouse target.
fn mouse_plan(target: &MouseTarget, zones: &[Zone]) -> Vec<(u8, u8, Effect)> {
    match target {
        MouseTarget::Chosen(m) if m.per_zone && !zones.is_empty() => zones
            .iter()
            .map(|(name, led)| {
                let z = m.zones.get(*name).unwrap_or(&m.all);
                (*led, z.brightness, effect(z))
            })
            .collect(),
        MouseTarget::Chosen(m) => vec![(LED_ALL, m.all.brightness, effect(&m.all))],
        MouseTarget::Off => vec![(LED_ALL, 0, Effect::Off)],
        MouseTarget::Level(c, b) => vec![(LED_ALL, *b, Effect::Static(c.to_led(100).0))],
    }
}

/// Sends `target` to the mouse. Returns false if the mouse did not answer.
pub fn apply_mouse(t: &mut dyn Transport, target: &MouseTarget, zones: &[Zone]) -> Result<bool> {
    for (led, brightness, effect) in mouse_plan(target, zones) {
        if !protocol::set_brightness(t, TID_MOUSE, false, led, color::led_level(brightness))?
            || !protocol::set_effect(t, TID_MOUSE, false, led, effect)?
        {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Sends `target` to the dock.
pub fn apply_dock(t: &mut dyn Transport, target: &DockTarget) -> Result<bool> {
    match target {
        DockTarget::Level(c) => protocol::set_dock_color(t, c.0).map(|_| true),
        DockTarget::Chosen(z) => {
            let e = effect(z);
            // Like the static colour, the dock may show the previous effect; send it twice.
            Ok(protocol::set_brightness(
                t,
                TID_DOCK,
                false,
                LED_ALL,
                color::led_level(z.brightness),
            )? && protocol::set_effect(t, TID_DOCK, false, LED_ALL, e)?
                && protocol::set_effect(t, TID_DOCK, false, LED_ALL, e)?)
        }
    }
}

/// Switches the mouse lighting off; `store` makes "off" what the mouse shows after it is
/// switched on again. Every zone is addressed, as each may hold an effect of its own.
pub fn mouse_off(t: &mut dyn Transport, zones: &[Zone], store: bool) -> Result<bool> {
    for led in std::iter::once(LED_ALL).chain(zones.iter().map(|z| z.1)) {
        if !protocol::set_effect(t, TID_MOUSE, store, led, Effect::Off)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Switches the dock's light ring off; `store` makes "off" what it shows after power-up.
pub fn dock_off(t: &mut dyn Transport, store: bool) -> Result<bool> {
    Ok(
        protocol::set_effect(t, TID_DOCK, store, LED_ALL, Effect::Off)?
            && protocol::set_effect(t, TID_DOCK, store, LED_ALL, Effect::Off)?,
    )
}

/// Remembers what was last sent to one device, and whether "off" was written to its flash in
/// this run.
pub struct Tracker<T> {
    name: &'static str,
    sent: Option<T>,
    flash_off: bool,
}

impl<T: LightTarget> Tracker<T> {
    pub fn new(name: &'static str) -> Self {
        Self {
            name,
            sent: None,
            flash_off: false,
        }
    }

    /// The device may no longer show what was sent (it went away, lost power, or the
    /// computer slept).
    pub fn forget(&mut self) {
        self.sent = None;
    }

    /// Brings the device to `target`. `send(target, store_off)` returns false if the device
    /// did not answer; `store_off` asks it to write "off" to the device's flash first, which
    /// happens once per run.
    pub fn update(&mut self, target: Option<T>, send: impl FnOnce(&T, bool) -> Result<bool>) {
        let Some(target) = target else {
            self.sent = None;
            return;
        };
        if !target.is_volatile() && self.sent.as_ref() == Some(&target) {
            return;
        }
        let store_off = !self.flash_off;
        match send(&target, store_off) {
            Ok(true) => {
                self.flash_off = true;
                self.sent = Some(target);
            }
            Ok(false) => self.sent = None,
            Err(e) => {
                crate::log::write(&format!("{} lighting: {e}", self.name));
                self.sent = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(f: impl FnOnce(&mut Config)) -> Config {
        let mut c = Config::default();
        f(&mut c);
        c
    }

    #[test]
    fn disabled_mouse_is_left_alone() {
        assert_eq!(mouse_target(&Config::default(), 50, false), None);
    }

    #[test]
    fn low_battery_turns_mouse_off_unless_charging() {
        let c = config(|c| {
            c.mouse_light.enabled = true;
            c.mouse_light.low_battery_off = true;
        });
        assert_eq!(mouse_target(&c, 19, false), Some(MouseTarget::Off));
        assert!(matches!(
            mouse_target(&c, 19, true),
            Some(MouseTarget::Chosen(_))
        ));
        assert!(matches!(
            mouse_target(&c, 20, false),
            Some(MouseTarget::Chosen(_))
        ));
    }

    #[test]
    fn mouse_can_follow_battery() {
        let c = config(|c| {
            c.mouse_light.enabled = true;
            c.mouse_light.follow_battery = true;
        });
        assert_eq!(
            mouse_target(&c, 100, false),
            Some(MouseTarget::Level(c.light.color(100), 100))
        );
    }

    #[test]
    fn per_zone_plan_uses_zone_settings_or_falls_back() {
        let zones: &[Zone] = &[("scroll", 0x01), ("logo", 0x04)];
        let c = config(|c| {
            c.mouse_light.per_zone = true;
            c.mouse_light.zones.insert(
                "logo".into(),
                ZoneLight {
                    effect: EffectKind::Spectrum,
                    ..Default::default()
                },
            );
        });
        let p = mouse_plan(&MouseTarget::Chosen(c.mouse_light.clone()), zones);
        assert_eq!(p.len(), 2);
        assert_eq!(p[0].0, 0x01);
        assert!(matches!(p[0].2, Effect::Static(_)));
        assert_eq!((p[1].0, p[1].2), (0x04, Effect::Spectrum));
        // Without a zone table everything goes to all zones at once.
        assert_eq!(
            mouse_plan(&MouseTarget::Chosen(c.mouse_light), &[]).len(),
            1
        );
    }

    #[test]
    fn dock_modes() {
        let battery = Config::default();
        assert!(matches!(
            dock_target(&battery, Some(80), None),
            Some(DockTarget::Level(_))
        ));
        assert_eq!(dock_target(&battery, None, None), None);
        let fx = config(|c| c.dock_mode = DockMode::Effect);
        assert_eq!(
            dock_target(&fx, None, None),
            Some(DockTarget::Chosen(fx.dock_effect))
        );
        // A preview always shows the previewed level.
        assert!(matches!(
            dock_target(&fx, None, Some(30)),
            Some(DockTarget::Level(_))
        ));
        let off = config(|c| c.dock_light_sync = false);
        assert_eq!(dock_target(&off, Some(80), Some(30)), None);
    }

    #[test]
    fn tracker_stores_off_once_and_sends_chosen_once() {
        let mut t: Tracker<DockTarget> = Tracker::new("test");
        let target = DockTarget::Chosen(ZoneLight::default());
        let mut calls = vec![];
        for _ in 0..3 {
            t.update(Some(target.clone()), |_, off| {
                calls.push(off);
                Ok(true)
            });
        }
        assert_eq!(calls, vec![true]);
        // After the device lost it, the target is sent again; "off" is not stored again.
        t.forget();
        t.update(Some(target), |_, off| {
            calls.push(off);
            Ok(true)
        });
        assert_eq!(calls, vec![true, false]);
    }
}
