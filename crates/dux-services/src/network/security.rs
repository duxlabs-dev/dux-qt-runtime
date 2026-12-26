//! Which security a Wi-Fi network has, from what its access points and settings say.
//!
//! Ported from src/network/nm/utils.cpp of dux-qt-runtime (LGPL-3.0-only).

use super::settings::{SettingsMap, setting};
use crate::service::named_enum;

named_enum! {
    /// From the most to the least secure.
    pub enum WifiSecurity: u8 {
        Wpa3SuiteB192 = 0 => "WPA3 Suite B 192-bit",
        Sae = 1 => "WPA3",
        Wpa2Eap = 2 => "WPA2 Enterprise",
        Wpa2Psk = 3 => "WPA2",
        WpaEap = 4 => "WPA Enterprise",
        WpaPsk = 5 => "WPA",
        StaticWep = 6 => "WEP",
        DynamicWep = 7 => "Dynamic WEP",
        Leap = 8 => "LEAP",
        Owe = 9 => "OWE",
        Open = 10 => "Open",
        Unknown = 11 => "Unknown",
    }
}

// NM80211ApFlags
const PRIVACY: u32 = 1;

// NMDeviceWifiCapabilities
const CIPHER_WEP40: u32 = 1;
const CIPHER_WEP104: u32 = 2;
const CIPHER_TKIP: u32 = 4;
const CIPHER_CCMP: u32 = 8;
const WPA: u32 = 16;
const RSN: u32 = 32;

// NM80211ApSecurityFlags
const PAIR_WEP40: u32 = 1;
const PAIR_WEP104: u32 = 2;
const PAIR_TKIP: u32 = 4;
const PAIR_CCMP: u32 = 8;
const GROUP_WEP40: u32 = 16;
const GROUP_WEP104: u32 = 32;
const GROUP_TKIP: u32 = 64;
const GROUP_CCMP: u32 = 128;
const KEY_PSK: u32 = 256;
const KEY_8021X: u32 = 512;
const KEY_SAE: u32 = 1024;
const KEY_OWE: u32 = 2048;
const KEY_OWE_TM: u32 = 4096;
const KEY_EAP_SUITE_B192: u32 = 8192;

/// What an access point and the device that sees it can do.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Abilities {
    pub device: u32,
    pub flags: u32,
    pub wpa: u32,
    pub rsn: u32,
}

impl Abilities {
    fn has(&self, capability: u32) -> bool {
        self.device & capability != 0
    }

    /// Whether the device knows a pairwise and a group cipher of the access point.
    fn shares_ciphers(&self, access_point: u32, wep_only: bool) -> bool {
        let shares = |ciphers: &[(u32, u32)]| {
            ciphers.iter().any(|(device, flag)| self.device & device != 0 && access_point & flag != 0)
        };
        let wep = [(CIPHER_WEP40, GROUP_WEP40), (CIPHER_WEP104, GROUP_WEP104)];
        if wep_only {
            // Static WEP has no pairwise ciphers.
            return shares(&wep);
        }
        let pair = [
            (CIPHER_WEP40, PAIR_WEP40),
            (CIPHER_WEP104, PAIR_WEP104),
            (CIPHER_TKIP, PAIR_TKIP),
            (CIPHER_CCMP, PAIR_CCMP),
        ];
        shares(&pair) && (shares(&wep) || shares(&[(CIPHER_TKIP, GROUP_TKIP), (CIPHER_CCMP, GROUP_CCMP)]))
    }

    fn shares_ccmp(&self, access_point: u32) -> bool {
        access_point & PAIR_CCMP != 0 && self.has(CIPHER_CCMP)
    }

    fn shares_tkip_or_ccmp(&self, access_point: u32) -> bool {
        access_point & PAIR_TKIP != 0 && self.has(CIPHER_TKIP) || self.shares_ccmp(access_point)
    }

    /// As nm_utils_security_valid() of libnm decides it for an infrastructure network.
    fn allow(&self, security: WifiSecurity) -> bool {
        let private = self.flags & PRIVACY != 0;
        let bare = self.wpa == 0 && self.rsn == 0;
        let wep = || private && (bare || self.shares_ciphers(self.wpa, true) || self.shares_ciphers(self.rsn, true));
        let personal = |key| self.has(RSN) && self.rsn & key != 0 && self.shares_tkip_or_ccmp(self.rsn);
        match security {
            WifiSecurity::Open => !private && bare,
            WifiSecurity::Leap => wep(),
            WifiSecurity::StaticWep => wep(),
            WifiSecurity::DynamicWep => {
                self.rsn == 0
                    && private
                    && (self.wpa == 0 || self.wpa & KEY_8021X != 0 && self.shares_ciphers(self.wpa, false))
            }
            WifiSecurity::WpaPsk => self.has(WPA) && self.wpa & KEY_PSK != 0 && self.shares_tkip_or_ccmp(self.wpa),
            WifiSecurity::Wpa2Psk => personal(KEY_PSK),
            WifiSecurity::Sae => personal(KEY_SAE),
            WifiSecurity::WpaEap => self.has(WPA) && self.wpa & KEY_8021X != 0 && self.shares_ciphers(self.wpa, false),
            WifiSecurity::Wpa2Eap => self.has(RSN) && self.rsn & KEY_8021X != 0 && self.shares_ciphers(self.rsn, false),
            WifiSecurity::Owe => self.has(RSN) && self.rsn & (KEY_OWE | KEY_OWE_TM) != 0,
            WifiSecurity::Wpa3SuiteB192 => self.has(RSN) && self.rsn & KEY_EAP_SUITE_B192 != 0,
            WifiSecurity::Unknown => false,
        }
    }

    pub fn best_security(&self) -> WifiSecurity {
        WifiSecurity::ALL.iter().copied().find(|security| self.allow(*security)).unwrap_or(WifiSecurity::Unknown)
    }
}

pub(super) fn security_of_settings(settings: &SettingsMap) -> WifiSecurity {
    let text = |key| setting(settings, "802-11-wireless-security", key).and_then(|value| value.as_str());
    let proto: Vec<String> = setting(settings, "802-11-wireless-security", "proto")
        .cloned()
        .and_then(|value| value.try_into().ok())
        .unwrap_or_default();
    let old = proto.iter().any(|p| p == "wpa") && proto.iter().any(|p| p == "rsn");
    match text("key-mgmt") {
        Some("none") => WifiSecurity::StaticWep,
        Some("ieee8021x") if text("auth-alg") == Some("leap") => WifiSecurity::Leap,
        Some("ieee8021x") => WifiSecurity::DynamicWep,
        Some("wpa-psk") if old => WifiSecurity::WpaPsk,
        Some("wpa-psk") => WifiSecurity::Wpa2Psk,
        Some("wpa-eap") if old => WifiSecurity::WpaEap,
        Some("wpa-eap") => WifiSecurity::Wpa2Eap,
        Some("sae") => WifiSecurity::Sae,
        Some("wpa-eap-suite-b-192") => WifiSecurity::Wpa3SuiteB192,
        Some("owe") => WifiSecurity::Owe,
        _ => WifiSecurity::Open,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn best_security() {
        // What real cards and access points report.
        let device = CIPHER_WEP40 | CIPHER_WEP104 | CIPHER_TKIP | CIPHER_CCMP | WPA | RSN;
        let ccmp = PAIR_CCMP | GROUP_CCMP;
        let best = |flags, wpa, rsn| Abilities { device, flags, wpa, rsn }.best_security();
        assert_eq!(best(0, 0, 0), WifiSecurity::Open);
        assert_eq!(best(PRIVACY, 0, 0), WifiSecurity::StaticWep);
        assert_eq!(best(PRIVACY, 0, ccmp | KEY_PSK), WifiSecurity::Wpa2Psk);
        assert_eq!(best(PRIVACY, 0, ccmp | KEY_PSK | KEY_SAE), WifiSecurity::Sae);
        assert_eq!(best(PRIVACY, PAIR_TKIP | GROUP_TKIP | KEY_PSK, 0), WifiSecurity::WpaPsk);
        assert_eq!(best(PRIVACY, 0, ccmp | KEY_8021X), WifiSecurity::Wpa2Eap);
        assert_eq!(best(PRIVACY, 0, ccmp | KEY_EAP_SUITE_B192), WifiSecurity::Wpa3SuiteB192);
        assert_eq!(best(0, 0, ccmp | KEY_OWE), WifiSecurity::Owe);
        let old = Abilities { device: 0, flags: PRIVACY, wpa: 0, rsn: ccmp | KEY_PSK };
        assert_eq!(old.best_security(), WifiSecurity::Unknown);
    }
}
