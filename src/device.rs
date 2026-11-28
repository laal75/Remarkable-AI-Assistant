use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::sync::Mutex;

/// Every device is normalized to this virtual page size: screenshots are scaled to it
/// before they go to the model, and the coordinates the model draws with are scaled
/// back from it to the device's real pen and touch ranges.
///
/// A unit is the same real length across the page and down it, and the same on every tablet
/// it is built for: about a 108th of an inch, a little over a quarter of a millimetre. So text
/// written, margins and the room left are the same size on the page wherever they are drawn,
/// and the writer's handwriting reaches the model at the same detail.
///
/// The Paper Pro's page (7.07 x 9.43 inches) is 768 x 1024 of them.
#[cfg(not(feature = "move"))]
pub const VIRTUAL_WIDTH: u32 = 768;
#[cfg(not(feature = "move"))]
pub const VIRTUAL_HEIGHT: u32 = 1024;
/// The Paper Pro Move's page (960 x 1696 pixels at 264 to the inch, 3.64 x 6.42 inches) is 395 x 698
#[cfg(feature = "move")]
pub const VIRTUAL_WIDTH: u32 = 395;
#[cfg(feature = "move")]
pub const VIRTUAL_HEIGHT: u32 = 698;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum DeviceModel {
    Remarkable2,
    RemarkablePaperPro,
    RemarkablePaperPure,
    RemarkablePaperProMove,
    Unknown,
}

/// How the pen and touch digitizers are oriented relative to the portrait page.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum InputOrientation {
    /// Digitizer axes match the portrait page (Paper Pro family).
    Portrait,
    /// reMarkable 2: the touch y axis is flipped and the pen digitizer is rotated 90°.
    Rm2,
}

impl DeviceModel {
    pub fn from_string(s: &str) -> Result<Self> {
        match s.to_lowercase().as_str() {
            "rm2" | "remarkable2" | "remarkable-2" => Ok(DeviceModel::Remarkable2),
            "rmpp" | "remarkable-paper-pro" | "remarkablepaperpro" | "paperpro" | "ferrari" => Ok(DeviceModel::RemarkablePaperPro),
            "rmpure" | "tatsu" | "paperpure" => Ok(DeviceModel::RemarkablePaperPure),
            "rmppm" | "move" | "chiappa" | "paperpromove" => Ok(DeviceModel::RemarkablePaperProMove),
            _ => Err(anyhow::anyhow!("Invalid device model: {}. Use 'rm2', 'rmpp', 'rmpure' or 'move'", s)),
        }
    }

    /// Identify the device from the platform codename in /etc/hwrevision.
    pub fn detect() -> Self {
        let Ok(hwrev) = std::fs::read_to_string("/etc/hwrevision") else {
            return DeviceModel::Unknown;
        };

        if hwrev.contains("ferrari 1.0") {
            DeviceModel::RemarkablePaperPro
        } else if hwrev.contains("reMarkable2 1.0") {
            DeviceModel::Remarkable2
        } else if hwrev.contains("tatsu 1.0") {
            DeviceModel::RemarkablePaperPure
        } else if hwrev.contains("chiappa 1.0") {
            DeviceModel::RemarkablePaperProMove
        } else {
            DeviceModel::Unknown
        }
    }

    pub fn name(&self) -> &str {
        match self {
            DeviceModel::Remarkable2 => "Remarkable2",
            DeviceModel::RemarkablePaperPro => "RemarkablePaperPro",
            DeviceModel::RemarkablePaperPure => "RemarkablePaperPure",
            DeviceModel::RemarkablePaperProMove => "RemarkablePaperProMove",
            DeviceModel::Unknown => "Unknown",
        }
    }

    // The per-device values below treat an unknown device as a reMarkable 2.

    pub fn input_orientation(&self) -> InputOrientation {
        match self {
            DeviceModel::Remarkable2 | DeviceModel::Unknown => InputOrientation::Rm2,
            DeviceModel::RemarkablePaperPro | DeviceModel::RemarkablePaperPure | DeviceModel::RemarkablePaperProMove => InputOrientation::Portrait,
        }
    }

    /// Touchscreen input device.
    pub fn touch_device_path(&self) -> &'static str {
        match self {
            DeviceModel::Remarkable2 | DeviceModel::Unknown => "/dev/input/event2",
            DeviceModel::RemarkablePaperPro | DeviceModel::RemarkablePaperPure | DeviceModel::RemarkablePaperProMove => "/dev/input/event3",
        }
    }

    /// Pen (marker) input device.
    pub fn pen_device_path(&self) -> &'static str {
        match self {
            DeviceModel::Remarkable2 | DeviceModel::Unknown => "/dev/input/event1",
            DeviceModel::RemarkablePaperPro | DeviceModel::RemarkablePaperPure | DeviceModel::RemarkablePaperProMove => "/dev/input/event2",
        }
    }

    /// Range of the touchscreen's ABS_MT_POSITION_X / ABS_MT_POSITION_Y values, as (width, height).
    pub fn touch_size(&self) -> (u32, u32) {
        match self {
            DeviceModel::Remarkable2 | DeviceModel::Unknown => (1404, 1872),
            DeviceModel::RemarkablePaperPro => (2065, 2833),
            DeviceModel::RemarkablePaperPure => (1776, 2400),
            DeviceModel::RemarkablePaperProMove => (1248, 2208),
        }
    }

    /// Maximum ABS_X / ABS_Y values of the pen digitizer along the page's (width, height).
    pub fn pen_size(&self) -> (i32, i32) {
        match self {
            DeviceModel::Remarkable2 | DeviceModel::Unknown => (15725, 20966),
            DeviceModel::RemarkablePaperPro => (11180, 15340),
            DeviceModel::RemarkablePaperPure => (9620, 13000),
            DeviceModel::RemarkablePaperProMove => (6760, 11960),
        }
    }

    /// The (width, height) of the page in framebuffer pixels, the right way up.
    pub fn page_size(&self) -> (u32, u32) {
        match self {
            DeviceModel::Remarkable2 | DeviceModel::Unknown => (1404, 1872),
            _ => self.framebuffer_size(),
        }
    }

    /// The (width, height), in framebuffer pixels, of the area the pen digitizer's range covers,
    /// starting from the page's top-left corner.
    ///
    /// Usually that is the whole page. The Paper Pro's framebuffer has been 1632x2154 since
    /// firmware 3.20, but its pen still spans the panel's own 1620x2160. Measured on
    /// firmware 3.29 by drawing crosses and finding them in a capture: without this,
    /// strokes land up to 10 pixels left and 6 pixels low of where they were aimed.
    pub fn pen_area_size(&self) -> (u32, u32) {
        match self {
            DeviceModel::RemarkablePaperPro => (1620, 2160),
            _ => self.page_size(),
        }
    }

    /// Where on the virtual page (768 x 1024) a pen digitizer position is
    pub fn pen_input_to_virtual(&self, (x, y): (i32, i32)) -> (f32, f32) {
        let (pen_width, pen_height) = self.pen_size();
        let (page_width, page_height) = self.page_size();
        let (area_width, area_height) = self.pen_area_size();
        let (x_fraction, y_fraction) = match self.input_orientation() {
            InputOrientation::Portrait => (x as f32 / pen_width as f32, y as f32 / pen_height as f32),
            // The digitizer is rotated: its x axis runs up the page and its y axis across it.
            InputOrientation::Rm2 => (y as f32 / pen_width as f32, 1.0 - x as f32 / pen_height as f32),
        };
        (
            x_fraction * area_width as f32 / page_width as f32 * VIRTUAL_WIDTH as f32,
            y_fraction * area_height as f32 / page_height as f32 * VIRTUAL_HEIGHT as f32,
        )
    }

    /// Framebuffer (width, height) in pixels, as stored in xochitl's memory.
    /// The reMarkable 2 stores it in landscape before firmware 3.24.
    pub fn framebuffer_size(&self) -> (u32, u32) {
        match self {
            DeviceModel::Remarkable2 | DeviceModel::Unknown => (1872, 1404),
            DeviceModel::RemarkablePaperPro => (1632, 2154),
            DeviceModel::RemarkablePaperPure => (1404, 1872),
            // The panel is 954 pixels wide; rows are padded to 960.
            DeviceModel::RemarkablePaperProMove => (960, 1696),
        }
    }
}

/// Keeps the tablet's memory running at full speed for as long as it is held.
///
/// The Paper Pro slows its memory bus down when little is going on, and whether the
/// screen is busy decides that, not how hard a program is working. Caught in the slow
/// mode, ghostwriter's own work takes about four times as long: 1.4 seconds for a
/// screenshot instead of 0.4, a second to plan a drawing instead of a quarter of one.
/// (Measured on firmware 3.29. The tablet spends about half its time in each mode.)
///
/// The kernel's bus frequency driver has a switch for this, which is turned off while
/// any `FullSpeed` is held and back on when the last is dropped. On a device without
/// the driver, holding one does nothing.
pub struct FullSpeed {
    switched: bool,
}

/// How many `FullSpeed`s are held that switched the slowing-down off.
static FULL_SPEED_HOLDERS: Mutex<usize> = Mutex::new(0);

impl FullSpeed {
    pub fn hold() -> Self {
        let mut holders = FULL_SPEED_HOLDERS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let switched = *holders > 0 || Self::set_bus_scaling(false);
        if switched {
            *holders += 1;
        }
        Self { switched }
    }

    /// Let the tablet slow its memory down again, in case an earlier run of
    /// ghostwriter was stopped while it held it at full speed.
    pub fn release_any_left_held() {
        Self::set_bus_scaling(true);
    }

    /// Turn the kernel's slowing-down of the memory bus on or off. Returns whether there was a switch to turn.
    fn set_bus_scaling(enabled: bool) -> bool {
        let Ok(devices) = std::fs::read_dir("/sys/bus/platform/drivers/imx_busfreq") else {
            return false;
        };
        let value = if enabled { "1" } else { "0" };
        // Every switch there is gets turned, not only the first that takes it
        let mut turned = false;
        for device in devices.flatten() {
            let switch = device.path().join("enable");
            if switch.exists() && std::fs::write(&switch, value).is_ok() {
                turned = true;
            }
        }
        turned
    }
}

impl Drop for FullSpeed {
    fn drop(&mut self) {
        if !self.switched {
            return;
        }
        let mut holders = FULL_SPEED_HOLDERS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        *holders = holders.saturating_sub(1);
        if *holders == 0 {
            Self::set_bus_scaling(true);
        }
    }
}

/// Firmware (major, minor) version from IMG_VERSION in /etc/os-release, if it can be read.
pub fn firmware_version() -> Option<(u32, u32)> {
    parse_firmware_version(&std::fs::read_to_string("/etc/os-release").ok()?)
}

fn parse_firmware_version(os_release: &str) -> Option<(u32, u32)> {
    let value = os_release.lines().find_map(|line| line.strip_prefix("IMG_VERSION="))?;
    let mut parts = value.trim_matches('"').split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    Some((major, minor))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_firmware_version_from_os_release() {
        let os_release = "ID=codex\nNAME=\"Codex Linux\"\nIMG_VERSION=\"3.29.1.0\"\n";
        assert_eq!(parse_firmware_version(os_release), Some((3, 29)));
        assert_eq!(parse_firmware_version("ID=ubuntu\n"), None);
        assert_eq!(parse_firmware_version("IMG_VERSION=\"garbage\"\n"), None);
    }

    #[test]
    fn from_string_accepts_each_device() {
        assert_eq!(DeviceModel::from_string("rm2").unwrap(), DeviceModel::Remarkable2);
        assert_eq!(DeviceModel::from_string("RMPP").unwrap(), DeviceModel::RemarkablePaperPro);
        assert_eq!(DeviceModel::from_string("tatsu").unwrap(), DeviceModel::RemarkablePaperPure);
        assert_eq!(DeviceModel::from_string("move").unwrap(), DeviceModel::RemarkablePaperProMove);
        assert!(DeviceModel::from_string("kindle").is_err());
    }
}

#[cfg(test)]
mod pen_position_tests {
    use super::*;

    #[test]
    fn pen_positions_come_back_to_where_they_were_aimed_on_the_page() {
        let device = DeviceModel::RemarkablePaperPro;
        let (pen_width, pen_height) = device.pen_size();
        let (page_width, page_height) = device.page_size();
        let (area_width, area_height) = device.pen_area_size();
        for (x, y) in [(100.0f32, 200.0f32), (384.0, 512.0), (700.0, 980.0)] {
            // As the pen aims at it when drawing
            let input_x = x / VIRTUAL_WIDTH as f32 * page_width as f32 / area_width as f32 * pen_width as f32;
            let input_y = y / VIRTUAL_HEIGHT as f32 * page_height as f32 / area_height as f32 * pen_height as f32;
            let (back_x, back_y) = device.pen_input_to_virtual((input_x.round() as i32, input_y.round() as i32));
            assert!((back_x - x).abs() < 0.5 && (back_y - y).abs() < 0.5, "{x},{y} came back as {back_x},{back_y}");
        }
    }
}
