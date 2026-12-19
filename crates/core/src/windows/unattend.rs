// SPDX-License-Identifier: GPL-3.0-or-later
//! Answer file for Windows Setup (autounattend.xml in the root directory of
//! the stick), with the same choices Rufus offers: skip the hardware checks
//! of Windows 11, set up a local account instead of a Microsoft account,
//! take over the regional settings, keep data collection and automatic
//! device encryption off. Setup still asks everything the file leaves open.

use crate::{Error, Result};

/// Name of the answer file that Windows Setup looks for on removable media.
pub const FILE_NAME: &str = "autounattend.xml";
/// Windows refuses longer user names.
const MAX_USER_NAME: usize = 20;
/// Characters Windows does not allow in user names.
const FORBIDDEN_IN_USER_NAME: &str = "\"/\\[]:;|=,+*?<>@";
/// Names of built-in accounts and groups.
const RESERVED_USER_NAMES: [&str; 6] = ["administrator", "guest", "defaultaccount", "system", "administrators", "users"];

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WindowsOptions {
    /// Install without TPM 2.0, Secure Boot and 4 GB of RAM.
    pub skip_hardware_check: bool,
    /// Allow setting up Windows without a Microsoft account and internet connection.
    pub skip_online_account: bool,
    /// Create this local administrator account, without password. Windows
    /// asks for a new password at the first sign-in.
    pub local_account: Option<String>,
    /// Language and region such as "de-DE" for keyboard, formats and
    /// display language; the display language needs to be on the medium.
    pub locale: Option<String>,
    /// Answer the privacy questions with "no".
    pub no_data_collection: bool,
    /// Keep Windows from encrypting the system drive on its own (BitLocker).
    pub no_device_encryption: bool,
}

impl WindowsOptions {
    pub fn is_empty(&self) -> bool {
        *self == WindowsOptions::default()
    }
}

/// Processor architecture as the answer file names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Architecture {
    X86,
    Amd64,
    Arm64,
}

impl Architecture {
    fn name(self) -> &'static str {
        match self {
            Architecture::X86 => "x86",
            Architecture::Amd64 => "amd64",
            Architecture::Arm64 => "arm64",
        }
    }
}

pub fn check_user_name(name: &str) -> Result<()> {
    let invalid = |why: &str| Err(Error::Unsupported(format!("user name \"{name}\" {why}")));
    if name.trim().is_empty() || name.trim() != name {
        return invalid("must not be empty or start or end with a space");
    }
    if name.chars().count() > MAX_USER_NAME {
        return invalid("is longer than 20 characters");
    }
    if name.chars().any(|c| FORBIDDEN_IN_USER_NAME.contains(c) || c.is_control()) || name.ends_with('.') {
        return invalid("contains characters Windows does not allow");
    }
    if RESERVED_USER_NAMES.contains(&name.to_lowercase().as_str()) {
        return invalid("is reserved by Windows");
    }
    Ok(())
}

/// Language tags such as de-DE or zh-Hant-TW.
fn check_locale(locale: &str) -> Result<()> {
    let valid = locale.len() <= 16
        && locale.split('-').count() >= 2
        && locale.split('-').all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric()));
    if valid { Ok(()) } else { Err(Error::Unsupported(format!("invalid locale: {locale}"))) }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;")
}

/// Settings of one component in one pass.
fn component(name: &str, architecture: Architecture, body: &str) -> String {
    format!(
        "    <component name=\"{name}\" processorArchitecture=\"{}\" publicKeyToken=\"31bf3856ad364e35\" language=\"neutral\" versionScope=\"nonSxS\" xmlns:wcm=\"http://schemas.microsoft.com/WMIConfig/2002/State\">\n{body}    </component>\n",
        architecture.name()
    )
}

/// Commands run in order; each is (command line, description).
fn commands(element: &str, kind: &str, list: &[(String, &str)]) -> String {
    let mut out = format!("      <{element}>\n");
    for (index, (command, description)) in list.iter().enumerate() {
        out += &format!(
            "        <{kind} wcm:action=\"add\">\n          <Order>{}</Order>\n          <Path>{}</Path>\n          <Description>{description}</Description>\n        </{kind}>\n",
            index + 1,
            escape(command)
        );
    }
    out + &format!("      </{element}>\n")
}

fn reg_dword(key: &str, value: &str) -> String {
    format!("reg add {key} /v {value} /t REG_DWORD /d 1 /f")
}

/// The answer file, `None` if no option is chosen.
pub fn answer_file(options: &WindowsOptions, architecture: Architecture) -> Result<Option<String>> {
    if options.is_empty() {
        return Ok(None);
    }
    if let Some(name) = &options.local_account {
        check_user_name(name)?;
    }
    if let Some(locale) = &options.locale {
        check_locale(locale)?;
    }
    let mut passes = String::new();

    // windowsPE: läuft in Windows Setup selbst, vor der Prüfung der Hardware.
    if options.skip_hardware_check {
        let lab = "HKLM\\SYSTEM\\Setup\\LabConfig";
        let list = [
            (reg_dword(lab, "BypassTPMCheck"), "Skip the TPM check"),
            (reg_dword(lab, "BypassSecureBootCheck"), "Skip the Secure Boot check"),
            (reg_dword(lab, "BypassRAMCheck"), "Skip the RAM check"),
        ];
        let body = commands("RunSynchronous", "RunSynchronousCommand", &list);
        passes += &format!(
            "  <settings pass=\"windowsPE\">\n{}  </settings>\n",
            component("Microsoft-Windows-Setup", architecture, &body)
        );
    }

    // specialize: in der installierten Registry, bevor die Ersteinrichtung beginnt.
    let mut specialize = Vec::new();
    if options.skip_online_account {
        specialize.push((reg_dword("HKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\OOBE", "BypassNRO"), "Allow setup without internet"));
    }
    if options.no_device_encryption {
        specialize.push((reg_dword("HKLM\\SYSTEM\\CurrentControlSet\\Control\\BitLocker", "PreventDeviceEncryption"), "No automatic device encryption"));
    }
    if !specialize.is_empty() {
        let body = commands("RunSynchronous", "RunSynchronousCommand", &specialize);
        passes += &format!(
            "  <settings pass=\"specialize\">\n{}  </settings>\n",
            component("Microsoft-Windows-Deployment", architecture, &body)
        );
    }

    // oobeSystem: die Ersteinrichtung nach dem ersten Start.
    let mut oobe = String::new();
    if let Some(locale) = &options.locale {
        let body = format!(
            "      <InputLocale>{locale}</InputLocale>\n      <SystemLocale>{locale}</SystemLocale>\n      <UILanguage>{locale}</UILanguage>\n      <UserLocale>{locale}</UserLocale>\n"
        );
        oobe += &component("Microsoft-Windows-International-Core", architecture, &body);
    }
    let mut shell = String::new();
    if options.no_data_collection || options.skip_online_account || options.local_account.is_some() {
        shell += "      <OOBE>\n";
        if options.no_data_collection {
            // 3: keine der empfohlenen Einstellungen, also auch keine Diagnosedaten.
            shell += "        <ProtectYourPC>3</ProtectYourPC>\n";
        }
        if options.skip_online_account || options.local_account.is_some() {
            shell += "        <HideOnlineAccountScreens>true</HideOnlineAccountScreens>\n";
        }
        shell += "      </OOBE>\n";
    }
    if let Some(name) = &options.local_account {
        let name = escape(name);
        shell += &format!(
            "      <UserAccounts>\n        <LocalAccounts>\n          <LocalAccount wcm:action=\"add\">\n            <Name>{name}</Name>\n            <Group>Administrators</Group>\n            <Password>\n              <Value></Value>\n              <PlainText>true</PlainText>\n            </Password>\n          </LocalAccount>\n        </LocalAccounts>\n      </UserAccounts>\n"
        );
        // Ohne Passwort angelegt, beim ersten Anmelden verlangt Windows ein neues.
        let list = [(format!("net user \"{}\" /logonpasswordchg:yes", options.local_account.as_deref().unwrap_or_default()), "Ask for a password at the first sign-in")];
        shell += &commands("FirstLogonCommands", "SynchronousCommand", &list).replace("<Path>", "<CommandLine>").replace("</Path>", "</CommandLine>");
    }
    if !shell.is_empty() {
        oobe += &component("Microsoft-Windows-Shell-Setup", architecture, &shell);
    }
    if !oobe.is_empty() {
        passes += &format!("  <settings pass=\"oobeSystem\">\n{oobe}  </settings>\n");
    }

    Ok(Some(format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!-- Created by urbformat -->\n<unattend xmlns=\"urn:schemas-microsoft-com:unattend\">\n{passes}</unattend>\n"
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> WindowsOptions {
        WindowsOptions {
            skip_hardware_check: true,
            skip_online_account: true,
            local_account: Some("Anna & Co".into()),
            locale: Some("de-DE".into()),
            no_data_collection: true,
            no_device_encryption: true,
        }
    }

    #[test]
    fn nothing_chosen_means_no_file() {
        assert_eq!(answer_file(&WindowsOptions::default(), Architecture::Amd64).unwrap(), None);
    }

    #[test]
    fn file_contains_every_choice_in_its_pass() {
        let xml = answer_file(&all(), Architecture::Amd64).unwrap().unwrap();
        let pe = xml.find("pass=\"windowsPE\"").unwrap();
        let specialize = xml.find("pass=\"specialize\"").unwrap();
        let oobe = xml.find("pass=\"oobeSystem\"").unwrap();
        assert!(pe < specialize && specialize < oobe);
        assert!(xml[pe..specialize].contains("BypassTPMCheck") && xml[pe..specialize].contains("BypassRAMCheck"));
        assert!(xml[specialize..oobe].contains("BypassNRO") && xml[specialize..oobe].contains("PreventDeviceEncryption"));
        assert!(xml[oobe..].contains("<Name>Anna &amp; Co</Name>"));
        assert!(xml[oobe..].contains("<CommandLine>net user &quot;Anna &amp; Co&quot; /logonpasswordchg:yes</CommandLine>"));
        assert!(xml.contains("<ProtectYourPC>3</ProtectYourPC>") && xml.contains("<UILanguage>de-DE</UILanguage>"));
        assert!(xml.contains("processorArchitecture=\"amd64\""));
        assert_eq!(xml.matches("<settings").count(), xml.matches("</settings>").count());
        assert_eq!(xml.matches("<component").count(), xml.matches("</component>").count());
    }

    #[test]
    fn only_hardware_check() {
        let options = WindowsOptions { skip_hardware_check: true, ..Default::default() };
        let xml = answer_file(&options, Architecture::Arm64).unwrap().unwrap();
        assert!(xml.contains("pass=\"windowsPE\"") && !xml.contains("oobeSystem") && !xml.contains("specialize"));
        assert!(xml.contains("processorArchitecture=\"arm64\""));
    }

    #[test]
    fn checks_user_names_and_locales() {
        assert!(check_user_name("Niklas").is_ok());
        for bad in ["", " x", "a/b", "Administrator", "x".repeat(21).as_str(), "dot."] {
            assert!(check_user_name(bad).is_err(), "{bad:?}");
        }
        assert!(check_locale("de-DE").is_ok() && check_locale("zh-Hant-TW").is_ok());
        assert!(check_locale("de").is_err() && check_locale("de-DE<").is_err());
    }
}
