#![cfg(windows)]

//! Windows restricted process launcher for the sandbox adapter.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::AsRawHandle;
use std::os::windows::io::FromRawHandle;
use std::os::windows::process::ExitStatusExt;
use std::process::ExitStatus;
use std::ptr::{null, null_mut};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use oppi_protocol::{ManagedNetworkConfig, NetworkPolicy, SandboxExecPlan};
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, HANDLE, HANDLE_FLAG_INHERIT, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOB_OBJECT_UILIMIT_DESKTOP, JOB_OBJECT_UILIMIT_DISPLAYSETTINGS, JOB_OBJECT_UILIMIT_EXITWINDOWS,
    JOB_OBJECT_UILIMIT_GLOBALATOMS, JOB_OBJECT_UILIMIT_HANDLES, JOB_OBJECT_UILIMIT_READCLIPBOARD,
    JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS, JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
    JOBOBJECT_BASIC_UI_RESTRICTIONS, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectBasicUIRestrictions, JobObjectExtendedLimitInformation, SetInformationJobObject,
    TerminateJobObject,
};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::StationsAndDesktops::{
    CloseDesktop, CreateDesktopW, DESKTOP_CREATEWINDOW, DESKTOP_ENUMERATE, DESKTOP_READOBJECTS,
    DESKTOP_WRITEOBJECTS, HDESK,
};
use windows_sys::Win32::System::Threading::{
    CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, CreateProcessAsUserW,
    DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT, GetCurrentProcessId,
    GetExitCodeProcess, InitializeProcThreadAttributeList, PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
    PROCESS_INFORMATION, ResumeThread, STARTF_USESTDHANDLES, STARTUPINFOEXW, TerminateProcess,
    UpdateProcThreadAttribute, WaitForSingleObject,
};

use super::{
    CapturedOutput, create_restricted_low_integrity_primary_token,
    create_restricted_low_integrity_primary_token_for_credentials, read_bounded,
};

pub(super) fn run_windows_restricted_plan(
    plan: &SandboxExecPlan,
    timeout_ms: u64,
    max_output_bytes: usize,
) -> Result<CapturedOutput, String> {
    let (mut stdout, out) = command_pipe()?;
    let (mut stderr, err) = command_pipe()?;
    let child = spawn_windows_restricted_background_plan(plan, out, err)?;
    let process = &child.process;
    let stdout_reader = thread::spawn(move || read_bounded(&mut stdout, max_output_bytes));
    let stderr_reader = thread::spawn(move || read_bounded(&mut stderr, max_output_bytes));

    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    let mut timed_out = false;
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        let wait_ms = remaining.as_millis().min(50) as u32;
        let wait = unsafe { WaitForSingleObject(process.process, wait_ms) };
        if wait == WAIT_OBJECT_0 {
            break;
        }
        if wait != WAIT_TIMEOUT {
            return Err(format_last_error("WaitForSingleObject"));
        }
        if Instant::now() >= deadline {
            timed_out = true;
            child.job.terminate(1);
            unsafe {
                WaitForSingleObject(process.process, 5_000);
            }
            break;
        }
    }

    let mut exit_code = 0_u32;
    let exit_ok = unsafe { GetExitCodeProcess(process.process, &mut exit_code) };
    if exit_ok == 0 {
        return Err(format_last_error("GetExitCodeProcess"));
    }
    // Close the job before joining readers so grandchildren cannot hold our pipes open.
    drop(child);
    let stdout = stdout_reader
        .join()
        .map_err(|_| "stdout reader panicked".to_string())?
        .map_err(|error| error.to_string())?;
    let stderr = stderr_reader
        .join()
        .map_err(|_| "stderr reader panicked".to_string())?
        .map_err(|error| error.to_string())?;

    Ok(CapturedOutput {
        exit_code: Some(exit_code as i32),
        stdout,
        stderr,
        timed_out,
    })
}

#[derive(Debug)]
pub(super) struct WindowsRestrictedBackgroundProcess {
    process: ProcessGuard,
    job: JobGuard,
    _desktop: PrivateDesktop,
}

// The process, job, and desktop handles are owned by this wrapper and are only
// closed from its methods/drop path, so moving the wrapper between worker
// threads preserves single ownership.
unsafe impl Send for WindowsRestrictedBackgroundProcess {}

impl WindowsRestrictedBackgroundProcess {
    pub(super) fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        self.process.try_wait()
    }

    pub(super) fn wait(&mut self) -> io::Result<ExitStatus> {
        self.process.wait()
    }

    pub(super) fn kill(&mut self) -> io::Result<()> {
        self.job.terminate(1);
        let _ = self.process.wait();
        Ok(())
    }
}

pub(super) fn spawn_windows_restricted_background_plan(
    plan: &SandboxExecPlan,
    stdout: File,
    stderr: File,
) -> Result<WindowsRestrictedBackgroundProcess, String> {
    let credentials = dedicated_sandbox_credentials_from_env();
    ensure_windows_network_enforcement(plan, credentials.as_ref())?;
    let token = if let Some(credentials) = credentials.as_ref() {
        create_restricted_low_integrity_primary_token_for_credentials(
            &credentials.username,
            credentials.domain.as_deref(),
            &credentials.password,
        )?
    } else {
        create_restricted_low_integrity_primary_token()?
    };
    let desktop = PrivateDesktop::create(&token.desktop_logon)?;
    let job = JobGuard::create()?;

    let mut command_line = to_wide_mut(&format!("cmd.exe /D /C {}", plan.command));
    let cwd = to_wide(OsStr::new(&plan.cwd));
    let mut env = environment_block_for_plan(plan);
    let mut desktop_name = desktop.startup_desktop_name();
    // A closed read pipe gives the non-interactive child EOF, never OPPi's own input.
    let (stdin, writer) = command_pipe()?;
    drop(writer);
    let streams = [
        stdin.as_raw_handle(),
        stdout.as_raw_handle(),
        stderr.as_raw_handle(),
    ];
    for handle in streams {
        if unsafe {
            windows_sys::Win32::Foundation::SetHandleInformation(
                handle,
                HANDLE_FLAG_INHERIT,
                HANDLE_FLAG_INHERIT,
            )
        } == 0
        {
            return Err(format_last_error("SetHandleInformation"));
        }
    }

    // Only the three owned streams may cross into this job, even for overlapping launches.
    let mut startup: STARTUPINFOEXW = unsafe { std::mem::zeroed() };
    startup.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
    startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    startup.StartupInfo.hStdInput = streams[0];
    startup.StartupInfo.hStdOutput = streams[1];
    startup.StartupInfo.hStdError = streams[2];
    startup.StartupInfo.lpDesktop = desktop_name.as_mut_ptr();
    let mut bytes = 0;
    unsafe {
        InitializeProcThreadAttributeList(null_mut(), 1, 0, &mut bytes);
    }
    if bytes == 0 {
        return Err(format_last_error("Size process attributes"));
    }
    let mut buffer = vec![0usize; bytes.div_ceil(std::mem::size_of::<usize>())];
    startup.lpAttributeList = buffer.as_mut_ptr().cast();
    if unsafe { InitializeProcThreadAttributeList(startup.lpAttributeList, 1, 0, &mut bytes) } == 0
    {
        return Err(format_last_error("InitializeProcThreadAttributeList"));
    }
    let mut info: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
    let error = if unsafe {
        UpdateProcThreadAttribute(
            startup.lpAttributeList,
            0,
            PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
            streams.as_ptr().cast(),
            std::mem::size_of_val(&streams),
            null_mut(),
            null_mut(),
        )
    } == 0
    {
        Some(format_last_error("UpdateProcThreadAttribute"))
    } else if unsafe {
        CreateProcessAsUserW(
            token.as_handle(),
            null(),
            command_line.as_mut_ptr(),
            null(),
            null(),
            1,
            CREATE_SUSPENDED | CREATE_UNICODE_ENVIRONMENT | EXTENDED_STARTUPINFO_PRESENT,
            env.as_mut_ptr().cast(),
            cwd.as_ptr(),
            &startup.StartupInfo,
            &mut info,
        )
    } == 0
    {
        Some(format_last_error("CreateProcessAsUserW"))
    } else {
        None
    };
    unsafe {
        DeleteProcThreadAttributeList(startup.lpAttributeList);
    }
    if let Some(error) = error {
        return Err(error);
    }
    let process = ProcessGuard::new(info.hProcess, info.hThread);
    if let Err(error) = job.assign(process.process) {
        // The new process is still suspended and has no job to clean it up.
        unsafe {
            TerminateProcess(process.process, 1);
        }
        return Err(error);
    }
    if unsafe { ResumeThread(process.thread) } == u32::MAX {
        return Err(format_last_error("ResumeThread"));
    }
    Ok(WindowsRestrictedBackgroundProcess {
        process,
        job,
        _desktop: desktop,
    })
}

fn command_pipe() -> Result<(File, File), String> {
    let mut read = null_mut();
    let mut write = null_mut();
    if unsafe { CreatePipe(&mut read, &mut write, null(), 0) } == 0 {
        return Err(format_last_error("CreatePipe"));
    }
    // Each fresh pipe end is owned by exactly one File.
    Ok(unsafe { (File::from_raw_handle(read), File::from_raw_handle(write)) })
}

#[derive(Debug)]
struct ProcessGuard {
    process: HANDLE,
    thread: HANDLE,
}

impl ProcessGuard {
    fn new(process: HANDLE, thread: HANDLE) -> Self {
        Self { process, thread }
    }

    fn try_wait(&self) -> io::Result<Option<ExitStatus>> {
        let mut exit_code = 0_u32;
        let ok = unsafe { GetExitCodeProcess(self.process, &mut exit_code) };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        if exit_code == 259 {
            Ok(None)
        } else {
            Ok(Some(ExitStatus::from_raw(exit_code)))
        }
    }

    fn wait(&self) -> io::Result<ExitStatus> {
        let wait = unsafe { WaitForSingleObject(self.process, u32::MAX) };
        if wait != WAIT_OBJECT_0 {
            return Err(io::Error::last_os_error());
        }
        self.try_wait()?
            .ok_or_else(|| io::Error::other("process still active after wait"))
    }
}

impl Drop for ProcessGuard {
    fn drop(&mut self) {
        unsafe {
            if !self.thread.is_null() {
                CloseHandle(self.thread);
            }
            if !self.process.is_null() {
                CloseHandle(self.process);
            }
        }
    }
}

#[derive(Debug)]
struct JobGuard {
    handle: HANDLE,
}

impl JobGuard {
    fn create() -> Result<Self, String> {
        unsafe {
            let job = CreateJobObjectW(null(), null());
            if job.is_null() {
                return Err(format_last_error("CreateJobObjectW"));
            }
            let guard = Self { handle: job };
            guard.configure()?;
            Ok(guard)
        }
    }

    fn configure(&self) -> Result<(), String> {
        unsafe {
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if SetInformationJobObject(
                self.handle,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const _,
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            ) == 0
            {
                return Err(format_last_error("SetInformationJobObject"));
            }
            let ui_limits = JOBOBJECT_BASIC_UI_RESTRICTIONS {
                UIRestrictionsClass: JOB_OBJECT_UILIMIT_DESKTOP
                    | JOB_OBJECT_UILIMIT_DISPLAYSETTINGS
                    | JOB_OBJECT_UILIMIT_EXITWINDOWS
                    | JOB_OBJECT_UILIMIT_GLOBALATOMS
                    | JOB_OBJECT_UILIMIT_HANDLES
                    | JOB_OBJECT_UILIMIT_READCLIPBOARD
                    | JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS
                    | JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
            };
            if SetInformationJobObject(
                self.handle,
                JobObjectBasicUIRestrictions,
                &ui_limits as *const _ as *const _,
                std::mem::size_of::<JOBOBJECT_BASIC_UI_RESTRICTIONS>() as u32,
            ) == 0
            {
                return Err(format_last_error("SetInformationJobObject UI restrictions"));
            }
        }
        Ok(())
    }

    fn assign(&self, process: HANDLE) -> Result<(), String> {
        let assigned = unsafe { AssignProcessToJobObject(self.handle, process) };
        if assigned == 0 {
            return Err(format_last_error("AssignProcessToJobObject"));
        }
        Ok(())
    }

    fn terminate(&self, exit_code: u32) {
        unsafe {
            TerminateJobObject(self.handle, exit_code);
        }
    }
}

impl Drop for JobGuard {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                CloseHandle(self.handle);
            }
        }
    }
}

#[derive(Debug)]
struct PrivateDesktop {
    handle: HDESK,
    name: String,
}

impl PrivateDesktop {
    fn create(logon: &str) -> Result<Self, String> {
        let name = format!(
            "oppi-sandbox-{}-{}",
            unsafe { GetCurrentProcessId() },
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        );
        let wide_name = to_wide(OsStr::new(&name));
        let access =
            DESKTOP_CREATEWINDOW | DESKTOP_ENUMERATE | DESKTOP_READOBJECTS | DESKTOP_WRITEOBJECTS;
        // Only this logon can use the private desktop. Match its label to the restricted token.
        let label = to_wide(OsStr::new(&format!(
            "D:P(A;;0x{access:x};;;{logon})S:(ML;;NW;;;LW)"
        )));
        let mut attrs = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: null_mut(),
            bInheritHandle: 0,
        };
        if unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                label.as_ptr(),
                SDDL_REVISION_1,
                &mut attrs.lpSecurityDescriptor,
                null_mut(),
            )
        } == 0
        {
            return Err(format_last_error("Create desktop label"));
        }
        let handle =
            unsafe { CreateDesktopW(wide_name.as_ptr(), null(), null(), 0, access, &attrs) };
        let error = handle
            .is_null()
            .then(|| format_last_error("CreateDesktopW"));
        unsafe { windows_sys::Win32::Foundation::LocalFree(attrs.lpSecurityDescriptor) };
        if let Some(error) = error {
            return Err(error);
        }
        Ok(Self { handle, name })
    }

    fn startup_desktop_name(&self) -> Vec<u16> {
        to_wide(OsStr::new(&format!("winsta0\\{}", self.name)))
    }

    fn close(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                CloseDesktop(self.handle);
            }
            self.handle = null_mut();
        }
    }
}

impl Drop for PrivateDesktop {
    fn drop(&mut self) {
        self.close();
    }
}

#[derive(Debug, Clone)]
struct DedicatedSandboxCredentials {
    username: String,
    domain: Option<String>,
    password: String,
}

fn dedicated_sandbox_credentials_from_env() -> Option<DedicatedSandboxCredentials> {
    let raw_username = std::env::var("OPPI_WINDOWS_SANDBOX_USERNAME").ok()?;
    let password = std::env::var("OPPI_WINDOWS_SANDBOX_PASSWORD").ok()?;
    let explicit_domain = std::env::var("OPPI_WINDOWS_SANDBOX_DOMAIN")
        .ok()
        .filter(|domain| !domain.is_empty());
    let (domain, username) = if let Some((domain, username)) = raw_username.split_once('\\') {
        (Some(domain.to_string()), username.to_string())
    } else {
        (explicit_domain, raw_username)
    };
    Some(DedicatedSandboxCredentials {
        username,
        domain,
        password,
    })
}

fn ensure_windows_network_enforcement(
    plan: &SandboxExecPlan,
    credentials: Option<&DedicatedSandboxCredentials>,
) -> Result<(), String> {
    if plan.network != NetworkPolicy::Disabled {
        return Ok(());
    }
    if credentials.is_none() {
        return Err("Windows disabled-network sandbox execution requires OPPI_WINDOWS_SANDBOX_USERNAME/OPPI_WINDOWS_SANDBOX_PASSWORD for a dedicated sandbox account with matching WFP filters; refusing to run instead of providing review-only network isolation".to_string());
    }
    if std::env::var("OPPI_WINDOWS_SANDBOX_WFP_READY").as_deref() != Ok("1") {
        return Err("Windows disabled-network sandbox execution requires OPPI_WINDOWS_SANDBOX_WFP_READY=1 after installing OPPi WFP filters for the dedicated sandbox account; refusing to run".to_string());
    }
    Ok(())
}

// cmd.exe silently drops inherited values longer than 8191 UTF-16 units.
// Preserve lookup order and never create a new directory by splitting an entry.
pub(super) fn cmd_path(value: &OsStr) -> Option<OsString> {
    const LIMIT: usize = 8191;
    if value.encode_wide().nth(LIMIT).is_none() {
        return None;
    }
    let mut budget = LIMIT + 1;
    let entries = std::env::split_paths(value).take_while(|dir| {
        let units = dir.as_os_str().encode_wide().count()
            + 1
            + if dir.as_os_str().encode_wide().any(|c| c == b';' as u16) {
                2
            } else {
                0
            };
        if units > budget {
            return false;
        }
        budget -= units;
        true
    });
    std::env::join_paths(entries).ok()
}

#[test]
fn overlong_cmd_path_keeps_only_complete_entries() {
    let normal = OsStr::new(r#"C:\Tools;"C:\Code;tools";C:\Windows\System32"#);
    assert!(cmd_path(normal).is_none());
    let mut long = normal.to_os_string();
    long.push(format!(r";C:\{}", "long".repeat(2200)));
    assert_eq!(cmd_path(&long).unwrap(), normal);
}

fn environment_block_for_plan(plan: &SandboxExecPlan) -> Vec<u16> {
    let mut env: BTreeMap<String, OsString> = std::env::vars_os()
        .filter_map(|(key, value)| Some((key.into_string().ok()?, value)))
        .filter(|(name, _)| !oppi_protocol::is_provider_credential_env(name))
        .collect();
    if let Some((_, value)) = env.iter_mut().find(|(k, _)| k.eq_ignore_ascii_case("PATH"))
        && let Some(shorter) = cmd_path(value)
    {
        *value = shorter;
    }
    if plan.network == NetworkPolicy::Disabled {
        for key in [
            "HTTP_PROXY",
            "HTTPS_PROXY",
            "ALL_PROXY",
            "NO_PROXY",
            "http_proxy",
            "https_proxy",
            "all_proxy",
            "no_proxy",
        ] {
            env.remove(key);
        }
    } else if let Some(config) = &plan.managed_network {
        apply_proxy_env_to_map(&mut env, config);
    }

    let mut block = Vec::new();
    for (key, value) in env {
        block.extend(OsStr::new(&key).encode_wide());
        block.push('=' as u16);
        block.extend(value.encode_wide());
        block.push(0);
    }
    block.push(0);
    block
}

fn apply_proxy_env_to_map(env: &mut BTreeMap<String, OsString>, config: &ManagedNetworkConfig) {
    if let Some(proxy) = &config.http_proxy {
        env.insert("HTTP_PROXY".to_string(), OsString::from(proxy));
        env.insert("http_proxy".to_string(), OsString::from(proxy));
    }
    if let Some(proxy) = &config.https_proxy {
        env.insert("HTTPS_PROXY".to_string(), OsString::from(proxy));
        env.insert("https_proxy".to_string(), OsString::from(proxy));
    }
    if let Some(proxy) = &config.all_proxy {
        env.insert("ALL_PROXY".to_string(), OsString::from(proxy));
        env.insert("all_proxy".to_string(), OsString::from(proxy));
    }
    if !config.no_proxy.is_empty() || config.allow_loopback {
        let mut entries = config.no_proxy.clone();
        if config.allow_loopback {
            entries.extend([
                "localhost".to_string(),
                "127.0.0.1".to_string(),
                "::1".to_string(),
            ]);
        }
        let no_proxy = entries.join(",");
        env.insert("NO_PROXY".to_string(), OsString::from(&no_proxy));
        env.insert("no_proxy".to_string(), OsString::from(no_proxy));
    }
}

fn to_wide(value: &OsStr) -> Vec<u16> {
    value.encode_wide().chain(std::iter::once(0)).collect()
}

fn to_wide_mut(value: &str) -> Vec<u16> {
    to_wide(OsStr::new(value))
}

fn format_last_error(operation: &str) -> String {
    let error = unsafe { GetLastError() };
    format!("{operation} failed: {error}")
}
