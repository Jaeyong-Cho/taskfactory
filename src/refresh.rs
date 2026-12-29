//! Reads the Tasks of a Source and the files they name. Independent of GPUI.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher as _};
use std::io::{self, Read};
use std::path::PathBuf;
use std::process::{Child, Command, Output, Stdio};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use chrono::{DateTime, Local, NaiveDateTime};
use serde::{Deserialize, Deserializer, Serialize};

use crate::change::{self, Snapshot, Tasks};
use crate::language::tr;
use crate::setup::Setup;
use crate::ssh_config;

/// Keeps a read from writing to the database (garbage collection, new recurrences) or
/// running hooks.
const READ_ONLY: [&str; 3] = ["rc.gc=0", "rc.recurrence=0", "rc.hooks=0"];

/// How the lines start in which `task` reports what it was started with, ahead of what is
/// wrong.
const OVERRIDE_REPORTS: [&str; 3] = [
    "TASKRC override:",
    "TASKDATA override:",
    "Configuration override ",
];

#[cfg(windows)]
pub(crate) const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// The name of this computer among the machines, in every language, so that switching the language
/// stays attached to it.
pub const THIS_COMPUTER: &str = "This computer";

/// The Tasks the table shows at a time.
pub const PAGE_SIZE: usize = 50;

/// Makes a text report print one Task per line in columns that `summary` can cut apart. A
/// column is at least as wide as its label, which fixes the widths of the ASCII ones.
const SUMMARY_REPORT: [&str; 11] = [
    "rc.verbose=nothing",
    // Passed by hand, as for `export`.
    "rc.context=",
    "rc.color=off",
    "rc.detection=off",
    "rc.defaultwidth=0",
    "rc.print.empty.columns=1",
    "rc.column.padding=1",
    "rc.row.padding=0",
    "rc.indent.report=0",
    "rc.report.next.columns=uuid,status,entry.epoch,start.epoch,end.epoch,tags.count,tags,project",
    "rc.report.next.labels=UUID                                ,STATUS   ,ENTRY     ,\
     START     ,END       ,COUNT,TAGS,PROJECT",
];

/// Makes a text report print every Task, whatever the Context, so that any change shows in it.
/// `modified` alone would miss the second of two changes within a second.
const REVISION_REPORT: [&str; 8] = [
    "rc.verbose=nothing",
    "rc.context=",
    "rc.defaultwidth=0",
    // An empty filter lists nothing.
    "rc.report.next.filter=status.any:",
    // The usual order, by urgency, moves with time.
    "rc.report.next.sort=uuid+",
    "rc.report.next.columns=uuid,modified.epoch,status,start.epoch,end.epoch,due.epoch,tags,\
     project,priority,depends,description.count",
    "rc.report.next.labels=1,2,3,4,5,6,7,8,9,10,11",
    "limit:0",
];

/// Where to learn which Source to read. The file is read anew at every refresh.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Config {
    /// The TOML file that chooses the Source.
    pub file: PathBuf,
    /// The name of the machine attached to. `None` for the first one listed.
    pub machine: Option<String>,
    /// The `task` to run on this computer when the file names no host. On Windows, where the app
    /// puts the one that it carries.
    pub local_task: PathBuf,
    /// What `~/` in the local `task` path stands for, and where `.ssh/config` is.
    pub home: Option<PathBuf>,
    /// The `ssh` program.
    pub ssh: PathBuf,
    /// The directory for the copies of an SSH host's files.
    pub copies: PathBuf,
    /// How long one run of `ssh` or `task` may take.
    pub timeout: Duration,
}

impl Config {
    /// `path` as a shell on this computer would read a leading `~/`.
    fn expand(&self, path: &str) -> PathBuf {
        match (path.strip_prefix("~/"), &self.home) {
            (Some(rest), Some(home)) => home.join(rest),
            _ => path.into(),
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct SourceSettings {
    host: Option<String>,
    task: Option<String>,
    #[serde(default)]
    machine: Vec<MachineSettings>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MachineSettings {
    name: Option<String>,
    host: String,
    task: Option<String>,
}

/// One word of a POSIX shell command, taken literally.
pub(crate) fn quote(word: &str) -> String {
    format!("'{}'", word.replace('\'', r"'\''"))
}

/// The path as a word of a POSIX shell command. The shell expands `~` only if it is left
/// unquoted.
fn quote_path(path: &str) -> String {
    match path.strip_prefix("~/") {
        Some(rest) => format!("~/{}", quote(rest)),
        None => quote(path),
    }
}

/// The Taskwarrior installation whose Tasks are shown.
struct Source {
    /// The `task` program, on the host if there is one.
    task: PathBuf,
    /// Whether the file names `task`.
    configured: bool,
    ssh: Option<Ssh>,
    timeout: Duration,
}

struct Ssh {
    program: PathBuf,
    host: String,
}

impl Ssh {
    /// Has the host's shell run `line`.
    fn command(&self, line: &str) -> Command {
        let mut command = Command::new(&self.program);
        // No password prompt to wait at, and no terminal.
        command.args(["-T", "-n", "-o", "BatchMode=yes", "-o", "ConnectTimeout=10"]);
        command.args(["--", &self.host, line]);
        command
    }
}

/// The machines by name: this computer or the top-level `host`, the others that the file lists,
/// then the hosts of `~/.ssh/config` that it does not.
fn machines(config: &Config) -> Result<Vec<(String, Source)>, Error> {
    let path = config.file.display().to_string();
    let bad = |said: &dyn fmt::Display| Error::new(ErrorKind::BadConfig, &path, said);
    let settings: Option<SourceSettings> = match fs::read_to_string(&config.file) {
        // Its message names the line and shows it.
        Ok(text) => Some(toml::from_str(&text).map_err(|error| bad(&error))?),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(bad(&error)),
    };
    let SourceSettings {
        host,
        task,
        machine,
    } = settings.unwrap_or_default();
    let filled = |key: &str, value: Option<&str>| match value {
        Some(value) if value.trim().is_empty() => Err(bad(&tr(
            format!("The value of `{key}` is empty."),
            format!("`{key}`의 값이 비어 있습니다."),
        ))),
        _ => Ok(()),
    };
    filled("host", host.as_deref())?;
    filled("task", task.as_deref())?;
    let remote = |host: String, task: Option<String>| Source {
        configured: task.is_some(),
        task: task.unwrap_or_else(|| "task".into()).into(),
        ssh: Some(Ssh {
            program: config.ssh.clone(),
            host,
        }),
        timeout: config.timeout,
    };
    let first = match host {
        Some(host) => (host.clone(), remote(host, task)),
        None => {
            let source = Source {
                configured: task.is_some(),
                task: task.map_or_else(|| config.local_task.clone(), |task| config.expand(&task)),
                ssh: None,
                timeout: config.timeout,
            };
            (THIS_COMPUTER.to_owned(), source)
        }
    };
    let mut machines = vec![first];
    for MachineSettings { name, host, task } in machine {
        filled("name", name.as_deref())?;
        filled("host", Some(&host))?;
        filled("task", task.as_deref())?;
        machines.push((name.unwrap_or_else(|| host.clone()), remote(host, task)));
    }
    let mut names = HashSet::new();
    if let Some((name, _)) = machines.iter().find(|(name, _)| !names.insert(name)) {
        return Err(bad(&tr(
            format!("More than one machine is named `{name}`."),
            format!("머신 이름 `{name}`이 겹칩니다."),
        )));
    }
    for host in config.home.iter().flat_map(|home| ssh_config::hosts(home)) {
        let listed = |(name, source): &(String, Source)| {
            *name == host || source.ssh.as_ref().is_some_and(|ssh| ssh.host == host)
        };
        if !machines.iter().any(listed) {
            machines.push((host.clone(), remote(host, None)));
        }
    }
    Ok(machines)
}

impl Source {
    /// That of the machine `config` is attached to.
    fn of(config: &Config) -> Result<Self, Error> {
        Self::attached(machines(config)?, config)
    }

    fn attached(machines: Vec<(String, Self)>, config: &Config) -> Result<Self, Error> {
        let wanted = config.machine.as_ref();
        machines
            .into_iter()
            .find(|(name, _)| wanted.is_none_or(|wanted| wanted == name))
            .map(|(_, source)| source)
            .ok_or_else(|| {
                let name = wanted.map_or("", String::as_str);
                let said = tr(
                    format!("There is no machine `{name}`."),
                    format!("머신 `{name}`이 없습니다."),
                );
                Error::new(
                    ErrorKind::BadConfig,
                    &config.file.display().to_string(),
                    &said,
                )
            })
    }

    /// Whether its `task` is the one that the app carries.
    fn carried(&self) -> bool {
        cfg!(windows) && self.ssh.is_none() && !self.configured
    }

    /// Puts the carried `task` in place, also after something has removed it.
    fn prepare(&self) -> Result<(), Error> {
        #[cfg(windows)]
        if self.carried() {
            crate::task_exe::unpack(&self.task)
                .map_err(|error| Error::new(ErrorKind::Unpack, &self.program(), &error))?;
        }
        Ok(())
    }

    fn command(&self, args: &[&str]) -> Command {
        let Some(ssh) = &self.ssh else {
            let mut command = Command::new(&self.task);
            command.args(READ_ONLY).args(args);
            return command;
        };
        // `ssh` hands the remote shell one line, so each word is quoted for it.
        let mut program = vec![quote_path(&self.task.to_string_lossy())];
        // A non-interactive shell on a Mac lacks Homebrew's directories.
        if !self.configured {
            let path = r#"PATH="$PATH:/opt/homebrew/bin:/usr/local/bin""#;
            program.splice(..0, ["env".into(), path.into()]);
        }
        let remote: Vec<String> = program
            .into_iter()
            .chain(READ_ONLY.into_iter().chain(args.iter().copied()).map(quote))
            .collect();
        ssh.command(&remote.join(" "))
    }

    /// Why the program ran and failed.
    fn failure(&self, status: Option<i32>, stderr: &str) -> ErrorKind {
        // What Taskwarrior 3 says before it gives up for lack of a `.taskrc`.
        if stderr.contains("Cannot proceed without rc file") {
            return ErrorKind::NoTaskrc;
        }
        match status {
            // 255 is `ssh` itself failing, and 127 the remote shell not finding the command.
            Some(255) if self.ssh.is_some() => {
                if stderr.contains("Host key verification failed") {
                    ErrorKind::HostKey
                } else if stderr.contains("Permission denied (")
                    || stderr.contains("Too many authentication failures")
                {
                    ErrorKind::Authentication
                } else {
                    ErrorKind::Connection
                }
            }
            Some(127) if self.ssh.is_some() => ErrorKind::RemoteTaskNotFound,
            _ => ErrorKind::Other,
        }
    }

    /// What would mend a failed read, if setting Taskwarrior up would.
    fn setup(&self, kind: ErrorKind) -> Option<Setup> {
        let missing = matches!(
            kind,
            ErrorKind::TaskNotFound | ErrorKind::RemoteTaskNotFound | ErrorKind::NoTaskrc
        );
        // Installing does not mend a wrong `task` path.
        (missing && !self.configured && !self.carried()).then(|| {
            let host = self.ssh.as_ref().map(|ssh| ssh.host.clone());
            Setup::new(host, kind != ErrorKind::NoTaskrc)
        })
    }

    fn program(&self) -> String {
        let task = self.task.display();
        match &self.ssh {
            Some(ssh) => format!("{}: {task}", ssh.host),
            None => task.to_string(),
        }
    }
}

#[derive(Clone, Default)]
pub struct State {
    /// What the `next` report lists, then the completed Tasks, the last completed first.
    pub summaries: Vec<Summary>,
    /// The UUIDs of the open Tasks that another open Task depends on.
    pub blocking: HashSet<String>,
    /// The name of the active Context, which narrows `summaries`.
    pub context: Option<String>,
    /// Why the last refresh failed. `summaries` then still holds what was read before.
    pub error: Option<Error>,
    /// Offered when the last refresh failed for lack of Taskwarrior or its `.taskrc`.
    pub setup: Option<Setup>,
    /// When `summaries` was read. `None` until a refresh succeeds.
    pub refreshed_at: Option<DateTime<Local>>,
    /// The `revision` that `summaries` was read at, or an older one.
    pub revision: u64,
    /// All Tasks, listed or not, to tell what has changed.
    pub tasks: Arc<Tasks>,
    /// The name of the machine that `tasks` was read from. Empty until a refresh succeeds.
    pub machine: String,
    /// The names of the machines when the file could last be read.
    pub machines: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub kind: ErrorKind,
    /// The program that was run and what it or the system said.
    detail: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    TaskNotFound,
    /// The `task.exe` that the app carries cannot be put in place.
    Unpack,
    NoTaskrc,
    BadOutput,
    SshNotFound,
    Connection,
    Authentication,
    HostKey,
    RemoteTaskNotFound,
    Timeout,
    BadConfig,
    /// A file that a Task names cannot be read.
    File,
    Other,
}

impl Error {
    /// `subject` is the program or file that `said` is about.
    fn new(kind: ErrorKind, subject: &str, said: &dyn fmt::Display) -> Self {
        let detail = format!("{subject}: {said}");
        Self { kind, detail }
    }

    /// What went wrong, and what the user can do about it.
    pub fn explained(&self) -> (&'static str, &'static str) {
        match self.kind {
            ErrorKind::TaskNotFound => (
                tr(
                    "Taskwarrior was not found.",
                    "Taskwarrior를 찾을 수 없습니다.",
                ),
                tr(
                    "Install Taskwarrior, or check the task path in the configuration file.",
                    "Taskwarrior를 설치하거나 설정 파일의 task 경로를 확인하세요.",
                ),
            ),
            ErrorKind::Unpack => (
                tr(
                    "The task.exe that the app carries could not be put in place.",
                    "앱에 들어 있는 task.exe를 준비하지 못했습니다.",
                ),
                tr(
                    "Check the disk space, and whether an antivirus program blocked task.exe.",
                    "디스크 공간을 확인하고, 백신 프로그램이 task.exe를 막았는지 확인하세요.",
                ),
            ),
            ErrorKind::NoTaskrc => (
                tr(
                    "Taskwarrior has no configuration file (.taskrc).",
                    "Taskwarrior의 설정 파일(.taskrc)이 없습니다.",
                ),
                tr(
                    "Run task once in a terminal to create it.",
                    "터미널에서 task를 한 번 실행하면 만들 수 있습니다.",
                ),
            ),
            ErrorKind::BadOutput => (
                tr(
                    "The answer of Taskwarrior could not be read.",
                    "Taskwarrior의 응답을 읽을 수 없습니다.",
                ),
                tr(
                    "Update Taskwarrior to the latest version, then try again.",
                    "Taskwarrior를 최신 버전으로 업데이트한 뒤 다시 시도하세요.",
                ),
            ),
            ErrorKind::SshNotFound => (
                tr(
                    "The ssh program was not found.",
                    "ssh 프로그램을 찾을 수 없습니다.",
                ),
                tr(
                    "Install OpenSSH, then try again.",
                    "OpenSSH를 설치한 뒤 다시 시도하세요.",
                ),
            ),
            ErrorKind::Connection => (
                tr("The SSH connection failed.", "SSH 접속에 실패했습니다."),
                tr(
                    "Check the network connection and the host name.",
                    "네트워크 연결과 호스트 이름을 확인하세요.",
                ),
            ),
            ErrorKind::Authentication => (
                tr("The SSH authentication failed.", "SSH 인증에 실패했습니다."),
                tr(
                    "The host needs key-based access that asks for no password.",
                    "비밀번호를 묻지 않는 키 접속이 필요합니다.",
                ),
            ),
            ErrorKind::HostKey => (
                tr(
                    "The SSH host key could not be verified.",
                    "SSH 호스트 키를 확인할 수 없습니다.",
                ),
                tr(
                    "Connect once with ssh in a terminal to register the host key.",
                    "터미널에서 ssh로 한 번 접속해 호스트 키를 등록하세요.",
                ),
            ),
            ErrorKind::RemoteTaskNotFound => (
                tr(
                    "Taskwarrior was not found on the remote computer.",
                    "원격 컴퓨터에서 Taskwarrior를 찾을 수 없습니다.",
                ),
                tr(
                    "Install Taskwarrior, or give its full path as task in the configuration file.",
                    "Taskwarrior를 설치하거나 설정 파일의 task에 전체 경로를 적으세요.",
                ),
            ),
            ErrorKind::Timeout => (
                tr(
                    "There was no answer in time.",
                    "제한 시간 안에 응답이 없습니다.",
                ),
                tr(
                    "Check the computer and the network, then try again.",
                    "컴퓨터와 네트워크 상태를 확인한 뒤 다시 시도하세요.",
                ),
            ),
            ErrorKind::BadConfig => (
                tr(
                    "The configuration file is not valid.",
                    "설정 파일이 잘못되었습니다.",
                ),
                tr(
                    "Press Show details to see what is wrong, then correct the file.",
                    "자세히를 눌러 잘못된 곳을 확인하고 파일을 고치세요.",
                ),
            ),
            ErrorKind::File => (
                tr("The file could not be read.", "파일을 읽을 수 없습니다."),
                tr(
                    "Check that the file exists and that you may read it.",
                    "파일이 있는지, 읽을 권한이 있는지 확인하세요.",
                ),
            ),
            ErrorKind::Other => (
                tr("Taskwarrior failed.", "Taskwarrior 실행에 실패했습니다."),
                tr(
                    "Press Show details to see what Taskwarrior reported.",
                    "자세히를 눌러 Taskwarrior가 알린 내용을 확인하세요.",
                ),
            ),
        }
    }

    /// The program that was run or the file that was read, and what was said about it.
    pub fn detail(&self) -> &str {
        &self.detail
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let (problem, remedy) = self.explained();
        write!(f, "{problem} {remedy}\n{}", self.detail)
    }
}

/// What is read of every listed Task.
#[derive(Clone, Deserialize)]
pub struct Summary {
    pub uuid: String,
    status: Status,
    /// Empty when the Task has none, as are `tags`.
    #[serde(default)]
    pub project: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default, deserialize_with = "local_time")]
    pub entry: Option<DateTime<Local>>,
    #[serde(default, deserialize_with = "local_time")]
    pub start: Option<DateTime<Local>>,
    /// When it was completed.
    #[serde(default, deserialize_with = "local_time")]
    pub end: Option<DateTime<Local>>,
}

/// A Task in full, as read for a page of the table.
#[derive(Clone, Deserialize)]
pub struct Task {
    #[serde(flatten)]
    pub summary: Summary,
    pub description: String,
    /// Empty when the Task has none.
    #[serde(default)]
    pub priority: String,
    #[serde(default, deserialize_with = "local_time")]
    pub due: Option<DateTime<Local>>,
    #[serde(default, deserialize_with = "local_time")]
    pub modified: Option<DateTime<Local>>,
    #[serde(default, deserialize_with = "local_time")]
    pub wait: Option<DateTime<Local>>,
    #[serde(default, deserialize_with = "local_time")]
    pub scheduled: Option<DateTime<Local>>,
    #[serde(default, deserialize_with = "local_time")]
    pub until: Option<DateTime<Local>>,
    pub urgency: f64,
    /// In the order they were added.
    #[serde(default)]
    pub annotations: Vec<Annotation>,
    /// Whether it is open and depends on a Task that is neither completed nor deleted.
    #[serde(skip)]
    pub blocked: bool,
    /// Whether it is open and another open Task, listed or not, depends on it.
    #[serde(skip)]
    pub blocking: bool,
    /// The Tasks it depends on, listed or not.
    #[serde(skip)]
    pub dependencies: Vec<Dependency>,
    #[serde(default)]
    depends: Vec<String>,
}

#[derive(Clone, Deserialize)]
pub struct Annotation {
    #[serde(default, deserialize_with = "local_time")]
    pub entry: Option<DateTime<Local>>,
    /// May span several lines.
    pub description: String,
}

#[derive(Clone)]
pub struct Dependency {
    pub uuid: String,
    pub description: String,
    pub status: Status,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    /// Also while waiting, since Taskwarrior 2.6.
    Pending,
    Waiting,
    Completed,
    Deleted,
    Recurring,
}

impl Status {
    /// As the Source reports it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Waiting => "waiting",
            Self::Completed => "completed",
            Self::Deleted => "deleted",
            Self::Recurring => "recurring",
        }
    }
}

impl Dependency {
    fn finished(&self) -> bool {
        matches!(self.status, Status::Completed | Status::Deleted)
    }
}

impl Summary {
    /// Whether someone has started it.
    pub fn active(&self) -> bool {
        self.start.is_some()
    }

    pub fn completed(&self) -> bool {
        matches!(self.status, Status::Completed)
    }

    /// How long it took, from its creation to its completion (`task done` erases `start`), or
    /// from its start to `now` while it is active. `None` for an open Task nobody has started.
    pub fn elapsed(&self, now: DateTime<Local>) -> Option<chrono::Duration> {
        let (from, to) = if self.completed() {
            (self.entry?, self.end?)
        } else {
            (self.start?, now)
        };
        Some((to - from).max(chrono::Duration::zero()))
    }
}

impl Task {
    /// How many of its dependencies are finished and how many it has, or `None` without any.
    pub fn progress(&self) -> Option<(usize, usize)> {
        let total = self.dependencies.len();
        let done = self.dependencies.iter().filter(|d| d.finished()).count();
        (total > 0).then_some((done, total))
    }

    /// Whether it is completed, active, blocked, both of these or none, in words.
    pub fn state_label(&self) -> &'static str {
        if self.summary.completed() {
            return tr("Completed", "완료");
        }
        match (self.summary.active(), self.blocked) {
            (true, true) => tr("Active, blocked", "진행 중, 막힘"),
            (true, false) => tr("Active", "진행 중"),
            (false, true) => tr("Blocked", "막힘"),
            (false, false) => "",
        }
    }
}

/// Converts the UTC timestamps of a JSON export, such as `20270101T090000Z`.
fn local_time<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<DateTime<Local>>, D::Error> {
    let text = String::deserialize(deserializer)?;
    let utc =
        NaiveDateTime::parse_from_str(&text, "%Y%m%dT%H%M%SZ").map_err(serde::de::Error::custom)?;
    Ok(Some(utc.and_utc().with_timezone(&Local)))
}

/// Reads the summaries of all listed Tasks. On failure, what was read before stays, except
/// the names of the machines, so that another one can be attached to.
pub fn refresh(mut previous: State, config: &Config) -> State {
    let source = machines(config).and_then(|machines| {
        previous.machines = machines.iter().map(|(name, _)| name.clone()).collect();
        Source::attached(machines, config)
    });
    let mut setup = None;
    let read = source.and_then(|source| {
        source
            .prepare()
            .and_then(|()| read(&source, &previous))
            .inspect_err(|error| setup = source.setup(error.kind))
    });
    match read {
        Ok(state) => State {
            // Found by name above, or else the first one listed.
            machine: (config.machine.clone())
                .or_else(|| previous.machines.first().cloned())
                .unwrap_or_default(),
            machines: previous.machines,
            ..state
        },
        Err(error) => State {
            error: Some(error),
            setup,
            ..previous
        },
    }
}

/// Whether the Tasks have changed since `state` was read, found out with a single run of `task`.
pub fn changed(state: &State, config: &Config) -> Result<bool, Error> {
    Ok(revision(&Source::of(config)?)? != state.revision)
}

/// A digest of all Tasks, which differs once any of them has changed.
fn revision(source: &Source) -> Result<u64, Error> {
    let mut hasher = DefaultHasher::new();
    report(source, &REVISION_REPORT)?.hash(&mut hasher);
    Ok(hasher.finish())
}

/// Every Task, listed or not.
fn snapshots(source: &Source) -> Result<Tasks, Error> {
    let tasks = export(source, &["status.any:", "export"])?
        .into_iter()
        .map(|task| {
            let snapshot = Snapshot {
                title: task.description,
                project: task.summary.project,
                status: task.summary.status,
                entry: task.summary.entry,
                start: task.summary.start,
                end: task.summary.end,
                due: task.due,
                scheduled: task.scheduled,
                depends: task.depends,
                annotations: task.annotations.iter().map(|a| a.entry).collect(),
                changed_at: task.modified,
            };
            (task.summary.uuid, snapshot)
        });
    Ok(tasks.collect())
}

fn read(source: &Source, previous: &State) -> Result<State, Error> {
    // First, so that a change during the reads below is still found afterwards.
    let revision = revision(source)?;
    // Exporting every Task is the slowest read, so it waits for a change.
    let all = if previous.refreshed_at.is_some() && previous.revision == revision {
        previous.tasks.clone()
    } else {
        let mut all = snapshots(source)?;
        change::carry_times(&previous.tasks, &mut all);
        Arc::new(all)
    };
    let context = active_context(source)?;
    let filter = context
        .as_ref()
        .and_then(|context| context.filter.as_deref());
    let mut tasks = summaries(source, filter, None)?;
    let mut completed = summaries(
        source,
        filter,
        Some("rc.report.next.filter=status:completed"),
    )?;
    // The user can redefine `next` to list completed Tasks itself.
    let listed: HashSet<&str> = tasks.iter().map(|task| task.uuid.as_str()).collect();
    completed.retain(|task| !listed.contains(task.uuid.as_str()));
    completed.sort_by_key(|task| Reverse(task.end));
    tasks.append(&mut completed);
    Ok(State {
        summaries: tasks,
        // Asked of Taskwarrior, since a Task that depends on a listed one may be unlisted.
        blocking: uuids(source, &["+BLOCKING", "_uuids"])?,
        context: context.map(|context| context.name),
        error: None,
        setup: None,
        refreshed_at: Some(Local::now()),
        revision,
        tasks: all,
        machine: String::new(),
        machines: Vec::new(),
    })
}

/// What the `next` report lists, narrowed by `filter` and with its own filter replaced by
/// `report_filter`, if these are given.
fn summaries(
    source: &Source,
    filter: Option<&str>,
    report_filter: Option<&str>,
) -> Result<Vec<Summary>, Error> {
    let mut args = SUMMARY_REPORT.to_vec();
    args.extend(report_filter);
    args.extend(filter);
    args.push("limit:0");
    String::from_utf8_lossy(&report(source, &args)?)
        .lines()
        // A sort with a break, such as `project+/`, separates groups with blank lines.
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            summary(line).ok_or_else(|| Error::new(ErrorKind::BadOutput, &source.program(), &line))
        })
        .collect()
}

/// What the `next` report prints with `args`.
fn report(source: &Source, args: &[&str]) -> Result<Vec<u8>, Error> {
    let output = output(source, &[args, &["next"]].concat())?;
    // A report that lists nothing exits with 1; what goes wrong in `task` exits with 2.
    if output.status.code() == Some(1) && output.stdout.is_empty() {
        return Ok(Vec::new());
    }
    succeeded(source, output)
}

/// One line of the report that `SUMMARY_REPORT` describes.
fn summary(line: &str) -> Option<Summary> {
    // Lines are right-trimmed, so they can end before a column does.
    let column = |from: usize, width: usize| {
        let text = line.get(from..line.len().min(from + width));
        text.unwrap_or_default().trim()
    };
    let time = |from| match column(from, 10) {
        "" => Some(None),
        epoch => DateTime::from_timestamp(epoch.parse().ok()?, 0)
            .map(|at| Some(at.with_timezone(&Local))),
    };
    let uuid = Some(column(0, 36)).filter(|uuid| uuid.len() == 36)?;
    let status = match column(37, 9) {
        "Pending" => Status::Pending,
        "Waiting" => Status::Waiting,
        "Completed" => Status::Completed,
        "Deleted" => Status::Deleted,
        "Recurring" => Status::Recurring,
        _ => return None,
    };
    let count: usize = match column(80, 5) {
        "" => 0,
        count => count.strip_prefix('[')?.strip_suffix(']')?.parse().ok()?,
    };
    let mut rest = line.get(86..).unwrap_or_default();
    let mut tags = Vec::new();
    for _ in 0..count {
        let (tag, after) = rest
            .trim_start()
            .split_once(' ')
            .unwrap_or((rest.trim(), ""));
        if tag.is_empty() {
            return None;
        }
        tags.push(tag.to_owned());
        rest = after;
    }
    Some(Summary {
        uuid: uuid.to_owned(),
        status,
        project: rest.trim().to_owned(),
        tags,
        entry: time(47)?,
        start: time(58)?,
        end: time(69)?,
    })
}

/// The Tasks with these UUIDs in full, in this order, leaving out those that are gone.
/// `blocking` is that of the `State`.
pub fn page(
    config: &Config,
    uuids: &[String],
    blocking: &HashSet<String>,
) -> Result<Vec<Task>, Error> {
    // Without any UUID, `export` would return every Task.
    if uuids.is_empty() {
        return Ok(Vec::new());
    }
    let source = Source::of(config)?;
    let mut args: Vec<&str> = uuids.iter().map(String::as_str).collect();
    args.push("export");
    let mut exported: HashMap<String, Task> = export(&source, &args)?
        .into_iter()
        .map(|task| (task.summary.uuid.clone(), task))
        .collect();
    let mut tasks: Vec<Task> = uuids
        .iter()
        .filter_map(|uuid| exported.remove(uuid))
        .collect();
    resolve_dependencies(&source, &mut tasks, blocking)?;
    Ok(tasks)
}

/// The UUIDs of the Tasks whose title or one of whose annotations contains `text`, ignoring
/// case.
pub fn find(config: &Config, text: &str) -> Result<HashSet<String>, Error> {
    let term = format!("description.contains:{text}");
    let args = ["rc.regex=0", "rc.search.case.sensitive=0", &term, "_uuids"];
    uuids(&Source::of(config)?, &args)
}

fn uuids(source: &Source, args: &[&str]) -> Result<HashSet<String>, Error> {
    let output = run(source, args)?;
    let text = String::from_utf8_lossy(&output);
    Ok(text.split_whitespace().map(String::from).collect())
}

/// The active Context.
struct Context {
    name: String,
    /// What it narrows the `next` report to, if it does.
    filter: Option<String>,
}

/// `export` ignores the Context, so its filter has to be passed to it.
fn active_context(source: &Source) -> Result<Option<Context>, Error> {
    let output = run(source, &["_show"])?;
    let text = String::from_utf8_lossy(&output);
    let config: HashMap<&str, &str> = text.lines().filter_map(|l| l.split_once('=')).collect();
    let Some(&name) = config.get("context").filter(|name| !name.is_empty()) else {
        return Ok(None);
    };
    // A Context defined by an older `task` has no `.read` and filters reads as it is.
    let filter = config
        .get(format!("context.{name}.read").as_str())
        .or_else(|| config.get(format!("context.{name}").as_str()))
        .filter(|filter| !filter.is_empty() && config.get("report.next.context") != Some(&"0"))
        // Parentheses keep an `or` from escaping the report's own filter.
        .map(|filter| format!("({filter})"));
    let name = name.to_string();
    Ok(Some(Context { name, filter }))
}

fn resolve_dependencies(
    source: &Source,
    tasks: &mut [Task],
    blocking: &HashSet<String>,
) -> Result<(), Error> {
    // A dependency can be off the page, or left out of the list, for example because it is
    // waiting.
    let listed: HashSet<&str> = tasks
        .iter()
        .map(|task| task.summary.uuid.as_str())
        .collect();
    let mut unlisted: Vec<&str> = tasks
        .iter()
        .flat_map(|task| &task.depends)
        .map(String::as_str)
        .filter(|uuid| !listed.contains(uuid))
        .collect();
    unlisted.sort_unstable();
    unlisted.dedup();
    // Without any UUID, `export` would return every Task.
    let others = if unlisted.is_empty() {
        Vec::new()
    } else {
        unlisted.push("export");
        export(source, &unlisted)?
    };

    let known: HashMap<String, Dependency> = tasks
        .iter()
        .chain(&others)
        .map(|task| {
            let dependency = Dependency {
                uuid: task.summary.uuid.clone(),
                description: task.description.clone(),
                status: task.summary.status,
            };
            (task.summary.uuid.clone(), dependency)
        })
        .collect();
    for task in tasks {
        task.dependencies = task
            .depends
            .iter()
            .filter_map(|uuid| known.get(uuid).cloned())
            .collect();
        task.blocked = !task.summary.completed()
            && task
                .dependencies
                .iter()
                .any(|dependency| !dependency.finished());
        task.blocking = blocking.contains(&task.summary.uuid);
    }
    Ok(())
}

fn export(source: &Source, args: &[&str]) -> Result<Vec<Task>, Error> {
    let output = run(source, args)?;
    serde_json::from_slice(&output)
        .map_err(|error| Error::new(ErrorKind::BadOutput, &source.program(), &error))
}

/// Where on this computer to read the file at `path` on the Source's computer. A file of an SSH
/// host is copied here anew.
pub fn file(config: &Config, path: &str) -> Result<PathBuf, Error> {
    let source = Source::of(config)?;
    let Some(ssh) = &source.ssh else {
        let local = config.expand(path);
        return match fs::metadata(&local) {
            Ok(_) => Ok(local),
            Err(error) => Err(Error::new(ErrorKind::File, path, &error)),
        };
    };
    let subject = format!("{}: {path}", ssh.host);
    let command = ssh.command(&format!("cat {}", quote_path(path)));
    let output = execute(&source, command, &subject)?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        // Any other status is that of `cat`.
        let kind = match output.status.code() {
            Some(255) => source.failure(Some(255), &stderr),
            _ => ErrorKind::File,
        };
        return Err(Error::new(kind, &subject, &stderr.trim()));
    }
    // Files of the same name in different directories stay apart.
    let mut hasher = DefaultHasher::new();
    (&ssh.host, path).hash(&mut hasher);
    let directory = config.copies.join(format!("{:016x}", hasher.finish()));
    // Windows allows fewer characters in a name.
    let name = path
        .rsplit('/')
        .next()
        .unwrap_or(path)
        .replace(|c: char| c.is_control() || r#"<>:"\|?*"#.contains(c), "_");
    let copy = directory.join(name);
    fs::create_dir_all(&directory)
        .and_then(|()| fs::write(&copy, output.stdout))
        .map_err(|error| Error::new(ErrorKind::File, &copy.display().to_string(), &error))?;
    Ok(copy)
}

/// Runs `task` without letting it change anything and returns what it printed.
fn run(source: &Source, args: &[&str]) -> Result<Vec<u8>, Error> {
    succeeded(source, output(source, args)?)
}

/// Runs `task` without letting it change anything, whether it then succeeds or not.
fn output(source: &Source, args: &[&str]) -> Result<Output, Error> {
    execute(source, source.command(args), &source.program())
}

/// Runs a command that asks for nothing. `subject` is what an error is about.
fn execute(source: &Source, mut command: Command, subject: &str) -> Result<Output, Error> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // The GUI has no console, so Windows would open one for the child.
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, CREATE_NO_WINDOW);
    command
        .spawn()
        .and_then(|child| output_within(child, source.timeout))
        .map_err(|error| {
            let kind = match error.kind() {
                io::ErrorKind::NotFound if source.ssh.is_some() => ErrorKind::SshNotFound,
                io::ErrorKind::NotFound => ErrorKind::TaskNotFound,
                io::ErrorKind::TimedOut => ErrorKind::Timeout,
                _ => ErrorKind::Other,
            };
            Error::new(kind, subject, &error)
        })
}

/// What a run printed, or why it failed.
fn succeeded(source: &Source, output: Output) -> Result<Vec<u8>, Error> {
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let kind = source.failure(output.status.code(), &stderr);
        let reported: Vec<&str> = stderr
            .trim()
            .lines()
            .filter(|line| !OVERRIDE_REPORTS.iter().any(|start| line.starts_with(start)))
            .collect();
        let said = format!("{}\n{}", output.status, reported.join("\n"));
        return Err(Error::new(kind, &source.program(), &said));
    }
    Ok(output.stdout)
}

/// Like `Child::wait_with_output`, but kills a child that takes longer than `timeout`.
fn output_within(mut child: Child, timeout: Duration) -> io::Result<Output> {
    let deadline = Instant::now() + timeout;
    let stdout = drain(child.stdout.take());
    let stderr = drain(child.stderr.take());
    let receive = |pipe: mpsc::Receiver<io::Result<Vec<u8>>>| {
        pipe.recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap_or_else(|_| Err(io::ErrorKind::TimedOut.into()))
    };
    let read = receive(stdout).and_then(|stdout| Ok((stdout, receive(stderr)?)));
    if read.is_err() {
        // It may have just exited by itself.
        let _ = child.kill();
    }
    let status = child.wait()?;
    let (stdout, stderr) = read?;
    Ok(Output {
        status,
        stdout,
        stderr,
    })
}

/// Reads a pipe to its end on another thread, so that neither pipe fills up and stalls the child.
fn drain(pipe: Option<impl Read + Send + 'static>) -> mpsc::Receiver<io::Result<Vec<u8>>> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let read = pipe.map_or(Ok(0), |mut pipe| pipe.read_to_end(&mut bytes));
        // Nobody is left to tell once the deadline has passed.
        let _ = sender.send(read.map(|_| bytes));
    });
    receiver
}
