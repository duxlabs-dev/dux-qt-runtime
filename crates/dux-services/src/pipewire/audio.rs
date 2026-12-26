//! The volumes and channels in PipeWire's parameters.

use super::pod::{Pod, object};

/// Position of a channel, a number of PipeWire's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PwAudioChannel(pub u32);

macro_rules! channels {
    ($($Name:ident = $value:literal => $text:literal,)*) => {
        #[allow(non_upper_case_globals)]
        impl PwAudioChannel {
            $(pub const $Name: Self = Self($value);)*
            pub const AuxRangeStart: Self = Self(0x1000);
            pub const AuxRangeEnd: Self = Self(0x1fff);
            pub const CustomRangeStart: Self = Self(0x10000);

            /// The channels that have a name of their own.
            pub const NAMED: &[(&str, Self)] = &[$((stringify!($Name), Self::$Name),)*];

            pub fn name(self) -> String {
                match self.0 {
                    $($value => $text.into(),)*
                    aux @ 0x1000..=0x1fff => format!("Aux {}", aux - 0x1000 + 1),
                    custom @ 0x10000.. => format!("Custom {}", custom - 0x10000 + 1),
                    _ => "Unknown".into(),
                }
            }
        }
    };
}

channels! {
    Unknown = 0 => "Unknown",
    NA = 1 => "N/A",
    Mono = 2 => "Mono",
    FrontLeft = 3 => "Front Left",
    FrontRight = 4 => "Front Right",
    FrontCenter = 5 => "Front Center",
    LowFrequencyEffects = 6 => "Low Frequency Effects",
    SideLeft = 7 => "Side Left",
    SideRight = 8 => "Side Right",
    FrontLeftCenter = 9 => "Front Left Center",
    FrontRightCenter = 10 => "Front Right Center",
    RearCenter = 11 => "Rear Center",
    RearLeft = 12 => "Rear Left",
    RearRight = 13 => "Rear Right",
    TopCenter = 14 => "Top Center",
    TopFrontLeft = 15 => "Top Front Left",
    TopFrontCenter = 16 => "Top Front Center",
    TopFrontRight = 17 => "Top Front Right",
    TopRearLeft = 18 => "Top Rear Left",
    TopRearCenter = 19 => "Top Rear Center",
    TopRearRight = 20 => "Top Rear Right",
    RearLeftCenter = 21 => "Rear Left Center",
    RearRightCenter = 22 => "Rear Right Center",
    FrontLeftWide = 23 => "Front Left Wide",
    FrontRightWide = 24 => "Front Right Wide",
    LowFrequencyEffects2 = 25 => "Low Frequency Effects 2",
    FrontLeftHigh = 26 => "Front Left High",
    FrontCenterHigh = 27 => "Front Center High",
    FrontRightHigh = 28 => "Front Right High",
    TopFrontLeftCenter = 29 => "Top Front Left Center",
    TopFrontRightCenter = 30 => "Top Front Right Center",
    TopSideLeft = 31 => "Top Side Left",
    TopSideRight = 32 => "Top Side Right",
    LowFrequencyEffectsLeft = 33 => "Low Frequency Effects Left",
    LowFrequencyEffectsRight = 34 => "Low Frequency Effects Right",
    BottomCenter = 35 => "Bottom Center",
    BottomLeftCenter = 36 => "Bottom Left Center",
    BottomRightCenter = 37 => "Bottom Right Center",
}

impl PwAudioChannel {
    /// What PipeWire calls it in a port's `audio.channel`.
    pub(super) fn short_name(self) -> String {
        const NAMES: [&str; 38] = [
            "UNK", "NA", "MONO", "FL", "FR", "FC", "LFE", "SL", "SR", "FLC", "FRC", "RC", "RL", "RR", "TC", "TFL",
            "TFC", "TFR", "TRL", "TRC", "TRR", "RLC", "RRC", "FLW", "FRW", "LFE2", "FLH", "FCH", "FRH", "TFLC", "TFRC",
            "TSL", "TSR", "LLFE", "RLFE", "BC", "BLC", "BRC",
        ];
        match self.0 {
            aux @ 0x1000..=0x1fff => format!("AUX{}", aux - 0x1000),
            other => NAMES.get(other as usize).copied().unwrap_or("UNK").into(),
        }
    }
}

const PROPS: u32 = 0x40002;
const MUTE: u32 = 0x10004;
const CHANNEL_VOLUMES: u32 = 0x10008;
const VOLUME_STEP: u32 = 0x1000a;
const CHANNEL_MAP: u32 = 0x1000b;

/// The volumes are as they are shown, not the factors that PipeWire has.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Volumes {
    pub volumes: Vec<f32>,
    pub channels: Vec<PwAudioChannel>,
    pub mute: bool,
    /// A device ignores changes smaller than this.
    pub step: Option<f32>,
}

impl Volumes {
    pub fn parse(pod: &Pod) -> Self {
        let get = |key| pod.object().and_then(|object| object.get(key));
        let volumes: Vec<f32> =
            get(CHANNEL_VOLUMES).map_or(&[][..], Pod::array).iter().filter_map(Pod::float).map(f32::cbrt).collect();
        let mut channels: Vec<_> =
            get(CHANNEL_MAP).map_or(&[][..], Pod::array).iter().filter_map(Pod::id).map(PwAudioChannel).collect();
        if channels.is_empty() {
            channels = default_channels(volumes.len());
        }
        let mute = get(MUTE).and_then(Pod::bool).unwrap_or_default();
        Self { volumes, channels, mute, step: get(VOLUME_STEP).and_then(Pod::float) }
    }
}

fn default_channels(count: usize) -> Vec<PwAudioChannel> {
    let channels: &[u32] = match count {
        1 => &[2],
        2 => &[3, 4],
        3 => &[3, 4, 6],
        4 => &[3, 4, 12, 13],
        5 => &[3, 4, 5, 7, 8],
        6 => &[3, 4, 5, 6, 7, 8],
        7 => &[3, 4, 5, 12, 13, 7, 8],
        8 => &[3, 4, 5, 6, 12, 13, 7, 8],
        _ => &[],
    };
    channels.iter().copied().map(PwAudioChannel).collect()
}

pub fn volumes_pod(volumes: &[f32]) -> Pod {
    let factors = volumes.iter().map(|volume| Pod::Float(volume * volume * volume)).collect();
    object(PROPS, super::PARAM_PROPS, [(CHANNEL_VOLUMES, Pod::Array(factors))])
}

pub fn mute_pod(muted: bool) -> Pod {
    object(PROPS, super::PARAM_PROPS, [(MUTE, Pod::Bool(muted))])
}

pub fn average(volumes: &[f32]) -> f32 {
    if volumes.is_empty() { 0.0 } else { volumes.iter().sum::<f32>() / volumes.len() as f32 }
}
