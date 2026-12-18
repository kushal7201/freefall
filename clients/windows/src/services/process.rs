//! Programs the app starts: the brain's Python, Ollama, and the short Python
//! commands. No window, ever.
//!
//! Each one is born inside a job object of its own that Windows ends with the
//! last handle to it. So nothing outlives the engine, however the engine ends,
//! and what a program starts itself (Ollama's model runner) ends with it.
//!
//! `std::process` cannot do this without a gap between the start and the job,
//! keeps copies of the environment it was given (the API keys), and hands down
//! every inheritable handle of the engine. Hence the plain Windows calls.

use std::ffi::c_void;
use std::fs::File;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::sync::Once;
use std::time::Duration;

use windows::Win32::Foundation::{HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation, WAIT_OBJECT_0, WIN32_ERROR};
use windows::Win32::System::JobObjects::{
    CreateJobObjectW, JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOB_OBJECT_LIMIT_PRIORITY_CLASS, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject, TerminateJobObject,
};
use windows::Win32::System::Threading::{
    BELOW_NORMAL_PRIORITY_CLASS, CREATE_NO_WINDOW, CREATE_UNICODE_ENVIRONMENT, CreateProcessW,
    DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT, GetExitCodeProcess, INFINITE,
    InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST, PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
    PROC_THREAD_ATTRIBUTE_JOB_LIST, PROCESS_INFORMATION, STARTF_USESTDHANDLES, STARTUPINFOEXW,
    UpdateProcThreadAttribute, WaitForSingleObject,
};
use windows::core::{BOOL, PCWSTR, PWSTR};

use super::environment::{Environment, wipe};

// Two calls whose features the crate does not enable.
windows::core::link!("kernel32.dll" "system" fn CreatePipe(read: *mut HANDLE, write: *mut HANDLE, attributes: *const c_void, size: u32) -> BOOL);
windows::core::link!("kernel32.dll" "system" fn SetErrorMode(mode: u32) -> u32);

/// No "the program cannot start because a DLL is missing" box (1) and no crash
/// box (2) from a program nobody sees: it would wait there for a click.
const NO_ERROR_BOXES: u32 = 1 | 2;

pub struct Program<'a> {
    pub path: &'a Path,
    pub args: &'a [String],
    pub env: &'a Environment,
    /// Its current folder.
    pub folder: Option<&'a Path>,
}

/// A running program and everything it starts. Dropping it ends them.
pub struct Process {
    job: OwnedHandle,
    process: OwnedHandle,
    /// Open as long as the program may run: the brain exits when it closes.
    _stdin: File,
    pub pid: u32,
}

impl Process {
    /// Starts `program` and hands over what it prints, errors included, in the
    /// order it prints it. The error is Windows' own number.
    pub fn start(program: &Program) -> Result<(Process, File), u32> {
        static ERROR_MODE: Once = Once::new();
        // SAFETY: a process-wide setting without pointers; children inherit it.
        ERROR_MODE.call_once(|| unsafe {
            let before = SetErrorMode(NO_ERROR_BOXES);
            SetErrorMode(before | NO_ERROR_BOXES);
        });
        let job = job()?;
        let (child_in, stdin) = pipe()?;
        let (output, child_out) = pipe()?;
        let given = [handle(&child_in), handle(&child_out)];
        for h in given {
            // SAFETY: a valid handle, owned by this function.
            unsafe { SetHandleInformation(h, HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT) }.map_err(number)?;
        }
        let jobs = [handle(&job)];
        let mut attributes = Attributes::new(2)?;
        // Only these two handles go down, whatever else is inheritable here.
        attributes.set(PROC_THREAD_ATTRIBUTE_HANDLE_LIST, &given)?;
        attributes.set(PROC_THREAD_ATTRIBUTE_JOB_LIST, &jobs)?;

        let mut start = STARTUPINFOEXW::default();
        start.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        start.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
        start.StartupInfo.hStdInput = given[0];
        start.StartupInfo.hStdOutput = given[1];
        start.StartupInfo.hStdError = given[1];
        start.lpAttributeList = attributes.list();

        let path = wide(program.path.as_os_str())?;
        let folder = program.folder.map(|f| wide(f.as_os_str())).transpose()?;
        let mut line = command_line(&program.path.to_string_lossy(), program.args);
        if line.contains('\0') {
            return Err(INVALID_PARAMETER);
        }
        line.push('\0');
        let mut line: Vec<u16> = line.encode_utf16().collect();
        let env = block(program.env)?;
        let mut info = PROCESS_INFORMATION::default();
        // SAFETY: every pointer is to a buffer of this function that outlives
        // the call; the strings and the block end with their zeros.
        let started = unsafe {
            CreateProcessW(
                PCWSTR(path.as_ptr()),
                Some(PWSTR(line.as_mut_ptr())),
                None,
                None,
                true,
                CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT | EXTENDED_STARTUPINFO_PRESENT,
                Some(env.as_ptr().cast()),
                folder.as_ref().map_or(PCWSTR::null(), |f| PCWSTR(f.as_ptr())),
                &start.StartupInfo,
                &mut info,
            )
        };
        wipe(env);
        started.map_err(number)?;
        // SAFETY: the two handles are new and nobody else's.
        let (process, _thread) = unsafe { (owned(info.hProcess), owned(info.hThread)) };
        Ok((
            Process {
                job,
                process,
                _stdin: stdin.into(),
                pid: info.dwProcessId,
            },
            output.into(),
        ))
    }

    /// Its exit code, once it has ended. Waits for that at most `longest`
    /// (None: as long as it takes).
    pub fn ended(&self, longest: Option<Duration>) -> Option<u32> {
        let wait = longest.map_or(INFINITE, |d| d.as_millis().min(u128::from(INFINITE - 1)) as u32);
        let mut code = 0;
        // SAFETY: a process handle this struct owns, and a place for the code.
        unsafe {
            if WaitForSingleObject(handle(&self.process), wait) != WAIT_OBJECT_0 {
                return None;
            }
            GetExitCodeProcess(handle(&self.process), &mut code).ok()?;
        }
        Some(code)
    }

    /// From now on it and everything it starts give way to what the user works
    /// with. The job holds them there: Ollama asks for a raised priority for
    /// its runner, and a small computer would stutter while a model thinks.
    /// Not from the start, because a program below the others needs minutes to
    /// start on a busy computer.
    pub fn give_way(&self) {
        let _ = limit(&self.job, Some(BELOW_NORMAL_PRIORITY_CLASS.0));
    }

    /// Ends it and everything it started. Does not wait.
    pub fn kill(&self) {
        // SAFETY: a job handle this struct owns.
        let _ = unsafe { TerminateJobObject(handle(&self.job), 1) };
    }
}

const INVALID_PARAMETER: u32 = 87;

fn job() -> Result<OwnedHandle, u32> {
    // SAFETY: a new job without a name, owned here.
    let job = unsafe { owned(CreateJobObjectW(None, PCWSTR::null()).map_err(number)?) };
    limit(&job, None)?;
    Ok(job)
}

/// The rules of a job: it ends with its last handle, a crash in it shows no
/// box, and with `priority` nothing in it runs at another one.
fn limit(job: &OwnedHandle, priority: Option<u32>) -> Result<(), u32> {
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    let basic = &mut limits.BasicLimitInformation;
    basic.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION;
    if let Some(class) = priority {
        basic.LimitFlags |= JOB_OBJECT_LIMIT_PRIORITY_CLASS;
        basic.PriorityClass = class;
    }
    // SAFETY: the limits are read during the call.
    unsafe {
        SetInformationJobObject(
            handle(job),
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            size_of_val(&limits) as u32,
        )
    }
    .map_err(number)
}

/// (the end to read from, the end to write to), neither inheritable.
fn pipe() -> Result<(OwnedHandle, OwnedHandle), u32> {
    let (mut read, mut write) = (HANDLE::default(), HANDLE::default());
    // SAFETY: both are written by the call, and owned here when it worked.
    unsafe {
        CreatePipe(&mut read, &mut write, std::ptr::null(), 0)
            .ok()
            .map_err(number)?;
        Ok((owned(read), owned(write)))
    }
}

/// What `CreateProcessW` takes besides its arguments.
struct Attributes {
    /// Aligned for pointers.
    list: Vec<usize>,
}

impl Attributes {
    fn new(count: u32) -> Result<Attributes, u32> {
        let mut size = 0;
        // SAFETY: the first call only asks for the size, the second one fills
        // a buffer of that size.
        unsafe {
            let _ = InitializeProcThreadAttributeList(None, count, None, &mut size);
            let mut list = vec![0usize; size.div_ceil(size_of::<usize>())];
            let place = LPPROC_THREAD_ATTRIBUTE_LIST(list.as_mut_ptr().cast());
            InitializeProcThreadAttributeList(Some(place), count, None, &mut size).map_err(number)?;
            Ok(Attributes { list })
        }
    }

    fn list(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        LPPROC_THREAD_ATTRIBUTE_LIST(self.list.as_mut_ptr().cast())
    }

    /// `handles` must live as long as the list: Windows keeps the pointer.
    fn set(&mut self, attribute: u32, handles: &[HANDLE]) -> Result<(), u32> {
        // SAFETY: an initialized list, and handles that the caller keeps.
        unsafe {
            UpdateProcThreadAttribute(
                self.list(),
                0,
                attribute as usize,
                Some(handles.as_ptr().cast()),
                size_of_val(handles),
                None,
                None,
            )
        }
        .map_err(number)
    }
}

impl Drop for Attributes {
    fn drop(&mut self) {
        // SAFETY: the list was initialized in `new`.
        unsafe { DeleteProcThreadAttributeList(self.list()) };
    }
}

/// `NAME=value`, each with a zero, and one more zero at the end.
fn block(env: &Environment) -> Result<Vec<u16>, u32> {
    // The size first: a buffer that grows leaves copies of the keys behind.
    let size: usize = env
        .iter()
        .map(|(name, value)| name.encode_wide().count() + value.encode_wide().count() + 2)
        .sum();
    let mut block = Vec::with_capacity(size + 2);
    for (name, value) in env.iter() {
        let start = block.len();
        block.extend(name.encode_wide());
        block.push(u16::from(b'='));
        block.extend(value.encode_wide());
        if block[start..].contains(&0) {
            wipe(block);
            return Err(INVALID_PARAMETER);
        }
        block.push(0);
    }
    block.extend([0, 0]);
    Ok(block)
}

/// One string that the program splits into `args` again (the rules of the
/// Microsoft C runtime, which Python and Go follow).
fn command_line(program: &str, args: &[String]) -> String {
    let mut line = format!("\"{program}\"");
    for arg in args {
        line.push(' ');
        if !arg.is_empty() && !arg.contains([' ', '\t', '\n', '\r', '\u{b}', '"']) {
            line.push_str(arg);
            continue;
        }
        line.push('"');
        let mut slashes = 0;
        for c in arg.chars() {
            match c {
                '\\' => slashes += 1,
                // Every backslash before a quote counts double, and the quote
                // needs one of its own.
                '"' => {
                    line.extend(std::iter::repeat_n('\\', slashes + 1));
                    slashes = 0;
                }
                _ => slashes = 0,
            }
            line.push(c);
        }
        line.extend(std::iter::repeat_n('\\', slashes));
        line.push('"');
    }
    line
}

fn wide(text: &std::ffi::OsStr) -> Result<Vec<u16>, u32> {
    let mut wide: Vec<u16> = text.encode_wide().collect();
    if wide.contains(&0) {
        return Err(INVALID_PARAMETER);
    }
    wide.push(0);
    Ok(wide)
}

fn handle(owned: &OwnedHandle) -> HANDLE {
    HANDLE(owned.as_raw_handle())
}

/// # Safety
/// `h` is open, and nobody else closes it.
unsafe fn owned(h: HANDLE) -> OwnedHandle {
    // SAFETY: the caller's promise.
    unsafe { OwnedHandle::from_raw_handle(h.0) }
}

/// Windows' own number of an error.
pub fn number(e: windows::core::Error) -> u32 {
    WIN32_ERROR::from_error(&e).map_or(e.code().0 as u32, |w| w.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::time::Instant;
    use windows::Win32::System::Threading::{GetPriorityClass, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

    fn cmd(script: &str, env: &Environment) -> (Process, File) {
        let shell = std::env::var_os("ComSpec").unwrap();
        let args: Vec<String> = ["/d", "/c", script].map(String::from).to_vec();
        Process::start(&Program {
            path: Path::new(&shell),
            args: &args,
            env,
            folder: None,
        })
        .unwrap()
    }

    fn all(mut output: File) -> String {
        let mut bytes = Vec::new();
        output.read_to_end(&mut bytes).unwrap();
        String::from_utf8_lossy(&bytes).into_owned()
    }

    /// Whether a process with this id runs, and its priority.
    fn running(pid: u32) -> Option<u32> {
        // SAFETY: plain queries on a handle that is owned right away.
        unsafe {
            let process = owned(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?);
            let mut code = 0;
            GetExitCodeProcess(handle(&process), &mut code).ok()?;
            (code == 259).then(|| GetPriorityClass(handle(&process)))
        }
    }

    #[test]
    fn output_errors_environment_and_exit_code_come_back() {
        let mut env = Environment::inherited();
        env.set("FREEFALL_TEST_WORD", "héllo=1");
        let (p, output) = cmd("echo out %FREEFALL_TEST_WORD%& echo err 1>&2& exit 7", &env);
        let text = all(output);
        assert!(
            text.starts_with("out h") && text.contains("llo=1\r\n") && text.ends_with("err \r\n"),
            "{text:?}"
        );
        assert_eq!(p.ended(Some(Duration::from_secs(10))), Some(7));
    }

    #[test]
    fn a_program_that_is_not_there_says_so() {
        let failed = Process::start(&Program {
            path: Path::new("C:\\freefall no such\\python.exe"),
            args: &[],
            env: &Environment::inherited(),
            folder: None,
        });
        assert!(matches!(failed, Err(2 | 3)), "file or folder not found");
    }

    /// Waits until `done`: what gives way on a busy computer takes a while to
    /// do anything.
    fn until(what: &str, done: impl Fn() -> bool) {
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed() < Duration::from_secs(300), "{what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn kill_ends_the_children_too_and_the_job_holds_the_priority() {
        // A shell that does what comes in through its stdin.
        let (mut p, output) = cmd("cmd /d /q", &Environment::inherited());
        writeln!(p._stdin, "start \"\" /b ping -n 900 127.0.0.1").unwrap();
        until("two shells and a ping", || in_job(&p).len() >= 3);
        p.give_way();
        // One more that asks for a raised priority, as Ollama's runner does.
        writeln!(p._stdin, "start \"\" /b /abovenormal ping -n 900 127.0.0.1").unwrap();
        until("one more ping", || in_job(&p).len() >= 4);
        let all_of_them = in_job(&p);
        for pid in &all_of_them {
            assert_eq!(running(*pid), Some(BELOW_NORMAL_PRIORITY_CLASS.0), "{pid}");
        }
        assert_eq!(p.ended(Some(Duration::ZERO)), None, "still running");
        p.kill();
        assert!(p.ended(Some(Duration::from_secs(60))).is_some());
        until("none is left", || all_of_them.iter().all(|pid| running(*pid).is_none()));
        // Its output ends with it: nobody else holds the other end of the pipe.
        let _ = all(output);
    }

    #[test]
    fn dropping_it_ends_it() {
        let (p, _output) = cmd("ping -n 900 127.0.0.1", &Environment::inherited());
        let pid = p.pid;
        assert!(running(pid).is_some());
        drop(p);
        until("it ends", || running(pid).is_none());
    }

    #[test]
    fn its_stdin_stays_open_while_it_runs() {
        // `more` reads stdin to its end: it must still wait.
        let (p, _output) = cmd("more", &Environment::inherited());
        assert_eq!(p.ended(Some(Duration::from_millis(500))), None);
    }

    #[test]
    fn arguments_survive_the_command_line() {
        let args = [
            "plain",
            "",
            "two words",
            "a \"quoted\" word",
            "ends with a slash\\",
            "\\\\server\\share x\\",
            "back\\\"slash",
            "tab\there",
            "ünï",
        ];
        let line = command_line("C:\\a b\\p.exe", &args.map(String::from));
        assert_eq!(
            line,
            "\"C:\\a b\\p.exe\" plain \"\" \"two words\" \"a \\\"quoted\\\" word\" \"ends with a slash\\\\\" \
             \"\\\\server\\share x\\\\\" \"back\\\\\\\"slash\" \"tab\there\" ünï"
        );
        // Windows' own reading of it.
        use windows::Win32::UI::Shell::CommandLineToArgvW;
        let wide: Vec<u16> = line.encode_utf16().chain([0]).collect();
        let mut count = 0;
        // SAFETY: a string with its zero; the array has `count` entries.
        let read: Vec<String> = unsafe {
            let array = CommandLineToArgvW(PCWSTR(wide.as_ptr()), &mut count);
            (0..count as usize)
                .map(|i| (*array.add(i)).to_string().unwrap())
                .collect()
        };
        assert_eq!(read[1..], args);
    }

    /// The ids of every process in its job.
    fn in_job(p: &Process) -> Vec<u32> {
        use windows::Win32::System::JobObjects::{
            JOBOBJECT_BASIC_PROCESS_ID_LIST, JobObjectBasicProcessIdList, QueryInformationJobObject,
        };
        let mut room = [0usize; 64];
        // SAFETY: the buffer is larger than the header, and the count Windows
        // writes says how many ids follow it.
        unsafe {
            QueryInformationJobObject(
                Some(handle(&p.job)),
                JobObjectBasicProcessIdList,
                room.as_mut_ptr().cast(),
                size_of_val(&room) as u32,
                None,
            )
            .unwrap();
            let list = &*room.as_ptr().cast::<JOBOBJECT_BASIC_PROCESS_ID_LIST>();
            let first = (&raw const list.ProcessIdList).cast::<usize>();
            (0..list.NumberOfProcessIdsInList as usize)
                .map(|i| *first.add(i) as u32)
                .collect()
        }
    }
}
