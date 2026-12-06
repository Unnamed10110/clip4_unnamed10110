//! "Start with Windows" (spec 16.5): the pure parts. The Task Scheduler definition and the test for
//! the `Run` entry older versions wrote. No registry, no COM.
//!
//! A scheduled task, not a `Run` entry: the manifest requires administrator, and Windows does not
//! start such a program from the `Run` key at sign-in.

/// Task name for the user with this SID. Task names are machine-wide, so each user needs their own.
pub fn task_name(sid: &str) -> String {
    format!("clip4 startup {sid}")
}

/// A task that starts `exe` with the highest privileges when the user `sid` signs in.
///
/// The settings override Task Scheduler's defaults, which would not start clip4 on battery, would
/// stop it after 72 hours and would run it (and its keyboard hook) below normal priority.
pub fn task_xml(sid: &str, exe: &str) -> String {
    let (sid, exe) = (escape(sid), escape(exe));
    format!(
        r#"<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>Starts clip4 when you sign in. Managed by clip4's "Start with Windows" option.</Description>
  </RegistrationInfo>
  <Triggers>
    <LogonTrigger>
      <Enabled>true</Enabled>
      <UserId>{sid}</UserId>
    </LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <UserId>{sid}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>HighestAvailable</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>5</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{exe}</Command>
    </Exec>
  </Actions>
</Task>
"#
    )
}

/// True if a `Run` value (`"C:\...\clip4.exe"`, quoted or not, no arguments) names `exe`.
///
/// Only such an entry may be turned into a task: any program of the user can write the `Run` key,
/// and the task runs as administrator without asking.
pub fn run_entry_names(value: &str, exe: &str) -> bool {
    let v = value.trim();
    let path = v.strip_prefix('"').and_then(|s| s.strip_suffix('"')).unwrap_or(v);
    !path.is_empty() && path.to_lowercase() == exe.to_lowercase()
}

fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_runs_for_one_user_with_highest_privileges_and_no_limits() {
        let x = task_xml("S-1-5-21-1-2-3-1001", r"C:\apps\clip4.exe");
        assert_eq!(x.matches("<UserId>S-1-5-21-1-2-3-1001</UserId>").count(), 2, "trigger and principal");
        for needed in [
            "<RunLevel>HighestAvailable</RunLevel>",
            "<DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>",
            "<StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>",
            "<ExecutionTimeLimit>PT0S</ExecutionTimeLimit>",
            "<Priority>5</Priority>",
            r"<Command>C:\apps\clip4.exe</Command>",
        ] {
            assert!(x.contains(needed), "missing {needed}");
        }
    }

    #[test]
    fn path_characters_cannot_break_out_of_the_xml() {
        let x = task_xml("S-1-5-18", r"C:\R&D\<x>\it's\clip4.exe");
        assert!(x.contains(r"<Command>C:\R&amp;D\&lt;x&gt;\it&apos;s\clip4.exe</Command>"));
    }

    #[test]
    fn only_a_run_entry_for_this_exe_is_recognised() {
        let exe = r"D:\apps\clip4.exe";
        assert!(run_entry_names("\"D:\\apps\\clip4.exe\"", exe));
        assert!(run_entry_names(r"d:\APPS\Clip4.exe", exe));
        assert!(!run_entry_names("\"C:\\Temp\\evil.exe\"", exe));
        assert!(!run_entry_names("\"D:\\apps\\clip4.exe\" --classic", exe));
        assert!(!run_entry_names("", exe));
    }
}
