//! 앱 상태와 키 입력 처리. 렌더링 코드는 없다 (`ui/`가 이 상태를 읽어서 그린다).

use std::cmp::Ordering;
use std::collections::HashSet;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use crate::delete::{Action, DeleteEvent, Report, Target};
#[cfg(test)]
use crate::model::Child;
use crate::model::{Artifact, Kind, ScanEvent, Status};

/// 목록 정렬 기준. `s`로 순환한다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortKey {
    /// 크기 큰 순.
    #[default]
    Size,
    /// 프로젝트 작업 시각이 오래된 순. 시각을 모르면 맨 뒤.
    Oldest,
    /// 경로 가나다순.
    Path,
}

impl SortKey {
    pub fn next(self) -> Self {
        match self {
            SortKey::Size => SortKey::Oldest,
            SortKey::Oldest => SortKey::Path,
            SortKey::Path => SortKey::Size,
        }
    }

    /// 목록 제목에 쓰는 이름.
    pub fn label(self) -> &'static str {
        match self {
            SortKey::Size => "크기순",
            SortKey::Oldest => "오래된 순",
            SortKey::Path => "경로순",
        }
    }

    pub fn compare(self, a: &Artifact, b: &Artifact) -> Ordering {
        let by_size = || b.bytes.cmp(&a.bytes).then_with(|| a.path.cmp(&b.path));
        match self {
            SortKey::Size => by_size(),
            SortKey::Oldest => match (a.project_modified, b.project_modified) {
                (Some(x), Some(y)) => x.cmp(&y).then_with(by_size),
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => by_size(),
            },
            SortKey::Path => a.path.cmp(&b.path),
        }
    }
}

/// 키 입력을 받는 패널.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Focus {
    #[default]
    List,
    /// 상세 패널의 "안쪽 크기". ↑↓로 하위 폴더를 고른다.
    Detail,
}

/// 상태줄 왼쪽 문구.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusMessage {
    pub text: String,
    /// 경고면 주황, 아니면 초록.
    pub warn: bool,
}

impl StatusMessage {
    pub fn ok(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            warn: false,
        }
    }

    pub fn warn(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            warn: true,
        }
    }
}

/// 삭제 진행 상태 (상태줄에 표시).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeleteProgress {
    /// 처리 중인 항목 번호 (0부터).
    pub index: usize,
    pub total: usize,
    pub path: PathBuf,
}

/// 스캔 진행 상태 (헤더에 표시).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ScanInfo {
    pub roots: usize,
    pub dirs: u64,
    /// 읽지 못한 폴더 수.
    pub errors: usize,
    /// 끝났으면 소요 시간.
    pub elapsed: Option<Duration>,
}

#[derive(Debug)]
pub struct App {
    /// `sort` 순서로 정렬된 전체 항목 (`min_size` 이상만).
    pub items: Vec<Artifact>,
    pub sort: SortKey,
    /// 보이는 목록 안에서의 커서 위치.
    pub cursor: usize,
    /// 목록 맨 위에 보이는 행.
    pub offset: usize,
    /// 사용자가 커서를 움직였는지. 움직이기 전에는 스캔 중에도 커서가 맨 위(가장 큰 항목)에 머문다.
    pub cursor_touched: bool,
    /// 목록에 한 번에 보이는 행 수. 메인 루프가 터미널 크기로 정해 준다.
    pub viewport: usize,
    pub selected: HashSet<PathBuf>,
    /// 스캔 중 찾은 오래된 항목을 자동으로 선택할지. 사용자가 선택을 바꾸면 꺼진다.
    pub auto_select: bool,
    /// `None`이면 `All` 탭.
    pub tab: Option<Kind>,
    pub scan: ScanInfo,
    /// 이번 세션에서 확보한 바이트.
    pub freed: u64,
    /// 상태줄 왼쪽에 보여줄 마지막 동작 결과.
    pub message: Option<StatusMessage>,
    pub focus: Focus,
    /// 상세 패널 "안쪽 크기"에서 고른 항목.
    pub child_cursor: usize,
    /// 상세 패널이 화면에 보이는지 (가로 100칸 이상). 메인 루프가 정해 준다.
    pub detail_visible: bool,
    /// `o`를 눌렀다. 메인 루프가 Finder에서 이 경로를 보여주고 비운다.
    pub reveal_request: Option<PathBuf>,
    /// 이번 스캔에서 찾은 경로 전체 (`min_size`보다 작은 것 포함). 삭제 재검증에 쓴다.
    pub found: HashSet<PathBuf>,
    /// 확인 창이 열려 있는지.
    pub confirm_open: bool,
    /// 확인 창에서 고른 삭제 방법. 메인 루프가 삭제 스레드를 시작하고 비운다.
    pub delete_request: Option<Action>,
    /// 삭제 진행 중이면 `Some`.
    pub deleting: Option<DeleteProgress>,
    /// 마지막으로 시작한 삭제 방법 (결과 문구용).
    pub last_action: Option<Action>,
    /// 삭제 중에 `q`를 눌렀다. 끝나면 종료한다.
    pub quit_after_delete: bool,
    /// 마지막 삭제에서 실패한 항목과 이유 (도움말 팝업에 보여준다).
    pub last_failures: Vec<(PathBuf, String)>,
    /// `--dry-run`. 확인 창과 결과 문구에 표시한다.
    pub dry_run: bool,
    /// `?` 도움말 팝업이 열려 있는지.
    pub help_open: bool,
    /// 작업 시각을 `2d ago`로 바꿀 때 기준 시각.
    pub now: SystemTime,
    /// 경로를 `~/...`로 줄여 보여줄 때 쓴다.
    pub home: Option<PathBuf>,
    pub active_days: u32,
    pub stale_days: u32,
    pub min_size: u64,
    /// 메인 루프가 그릴 때마다 1씩 늘린다 (스피너).
    pub tick: u64,
    /// `R`을 눌렀다. 메인 루프가 새 스캔을 시작하고 `start_scan`을 부른다.
    pub rescan_requested: bool,
    pub should_quit: bool,
}

impl App {
    pub fn new(
        now: SystemTime,
        home: Option<PathBuf>,
        active_days: u32,
        stale_days: u32,
        min_size: u64,
    ) -> Self {
        Self {
            items: Vec::new(),
            sort: SortKey::Size,
            cursor: 0,
            offset: 0,
            cursor_touched: false,
            viewport: 10,
            selected: HashSet::new(),
            auto_select: true,
            tab: None,
            scan: ScanInfo::default(),
            freed: 0,
            message: None,
            focus: Focus::List,
            child_cursor: 0,
            detail_visible: true,
            reveal_request: None,
            found: HashSet::new(),
            confirm_open: false,
            delete_request: None,
            deleting: None,
            last_action: None,
            quit_after_delete: false,
            last_failures: Vec::new(),
            dry_run: false,
            help_open: false,
            now,
            home,
            active_days,
            stale_days,
            min_size,
            tick: 0,
            rescan_requested: false,
            should_quit: false,
        }
    }

    /// 새 스캔을 시작할 때 이전 결과를 모두 지운다. 이번 세션에서 확보한 합계는 남긴다.
    pub fn start_scan(&mut self, roots: usize, now: SystemTime) {
        self.items.clear();
        self.found.clear();
        self.selected.clear();
        self.auto_select = true;
        self.cursor = 0;
        self.offset = 0;
        self.cursor_touched = false;
        self.scan = ScanInfo {
            roots,
            ..ScanInfo::default()
        };
        self.message = None;
        self.focus = Focus::List;
        self.child_cursor = 0;
        self.now = now;
        self.rescan_requested = false;
    }

    pub fn is_scanning(&self) -> bool {
        self.scan.elapsed.is_none()
    }

    /// 스캔 스레드에서 온 이벤트 하나를 반영한다.
    pub fn apply(&mut self, event: ScanEvent) {
        match event {
            ScanEvent::Found(a) => self.insert(a),
            ScanEvent::Progress { dirs } => self.scan.dirs = dirs,
            ScanEvent::Done { dirs, elapsed } => {
                self.scan.dirs = dirs;
                self.scan.elapsed = Some(elapsed);
            }
            ScanEvent::Error { .. } => self.scan.errors += 1,
        }
    }

    /// 정렬 순서를 지키며 넣는다. 커서는 가리키던 항목을 따라간다.
    fn insert(&mut self, a: Artifact) {
        self.found.insert(a.path.clone());
        if a.bytes < self.min_size || self.items.iter().any(|x| x.path == a.path) {
            return;
        }
        let keep = self
            .current()
            .filter(|_| self.cursor_touched)
            .map(|c| c.path.clone());
        if self.auto_select && a.status == Status::Stale {
            self.selected.insert(a.path.clone());
        }
        let sort = self.sort;
        let at = self
            .items
            .partition_point(|x| sort.compare(x, &a) != Ordering::Greater);
        self.items.insert(at, a);
        self.follow(keep, true);
    }

    /// `path` 항목이 보이면 커서를 그리로 옮긴다. `keep_row`면 커서가 화면의 같은 줄에 머물게 한다.
    fn follow(&mut self, path: Option<PathBuf>, keep_row: bool) {
        if let Some(path) = path {
            if let Some(pos) = self
                .visible()
                .iter()
                .position(|&i| self.items[i].path == path)
            {
                // 커서가 화면에서 같은 줄에 머물도록 위쪽 삽입만큼 화면도 내린다.
                if keep_row && pos > self.cursor {
                    self.offset += pos - self.cursor;
                }
                self.cursor = pos;
            }
        }
        self.clamp();
    }

    /// 스캔 결과를 통째로 넣는다. 작은 항목은 빼고 크기순으로 정렬한다.
    pub fn set_items(&mut self, items: Vec<Artifact>) {
        self.items = items
            .into_iter()
            .filter(|a| a.bytes >= self.min_size)
            .collect();
        let sort = self.sort;
        self.items.sort_by(|a, b| sort.compare(a, b));
        self.clamp();
    }

    /// 현재 탭에 보이는 항목의 `items` 인덱스.
    pub fn visible(&self) -> Vec<usize> {
        self.items
            .iter()
            .enumerate()
            .filter(|(_, a)| self.tab.is_none_or(|k| a.kind == k))
            .map(|(i, _)| i)
            .collect()
    }

    /// 커서가 가리키는 항목.
    pub fn current(&self) -> Option<&Artifact> {
        self.visible().get(self.cursor).map(|&i| &self.items[i])
    }

    /// 탭 하나의 합계. `None`이면 전체.
    pub fn total(&self, kind: Option<Kind>) -> u64 {
        self.items
            .iter()
            .filter(|a| kind.is_none_or(|k| a.kind == k))
            .map(|a| a.bytes)
            .sum()
    }

    pub fn selected_items(&self) -> impl Iterator<Item = &Artifact> {
        self.items
            .iter()
            .filter(|a| self.selected.contains(&a.path))
    }

    pub fn set_viewport(&mut self, rows: usize) {
        self.viewport = rows.max(1);
        self.clamp();
    }

    /// 상세 패널이 숨겨지면 포커스를 목록으로 돌린다.
    pub fn set_detail_visible(&mut self, visible: bool) {
        self.detail_visible = visible;
        if !visible {
            self.focus = Focus::List;
        }
    }

    pub fn handle_key(&mut self, key: KeyEvent) {
        if key.kind == KeyEventKind::Release {
            return;
        }
        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
            self.request_quit();
            return;
        }
        if self.help_open {
            // 도움말은 아무 키로나 닫는다. q는 종료로 이어지지 않게 닫기만 한다.
            self.help_open = false;
            return;
        }
        if self.confirm_open {
            self.handle_confirm_key(key.code);
            return;
        }
        if self.focus == Focus::Detail && self.handle_detail_key(key.code) {
            return;
        }
        let page = self.viewport.saturating_sub(1).max(1);
        match key.code {
            KeyCode::Char('q') => self.request_quit(),
            KeyCode::Down | KeyCode::Char('j') => self.move_by(1),
            KeyCode::Up | KeyCode::Char('k') => self.move_by(-1),
            KeyCode::PageDown => self.move_by(page as isize),
            KeyCode::PageUp => self.move_by(-(page as isize)),
            KeyCode::Home | KeyCode::Char('g') => self.move_to(0),
            KeyCode::End | KeyCode::Char('G') => self.move_to(usize::MAX),
            KeyCode::Char('R') if self.deleting.is_some() => {
                self.message = Some(StatusMessage::warn(
                    "삭제가 끝난 뒤에 다시 스캔할 수 있어요",
                ))
            }
            KeyCode::Char('R') => self.rescan_requested = true,
            KeyCode::Char('d') => self.open_confirm(),
            KeyCode::Char('?') => self.help_open = true,
            KeyCode::Char(' ') => self.toggle_current(),
            KeyCode::Char('a') => self.select_stale(),
            KeyCode::Char('x') => {
                self.auto_select = false;
                self.selected.clear();
            }
            KeyCode::Tab => self.switch_tab(1),
            KeyCode::BackTab => self.switch_tab(-1),
            KeyCode::Char(c @ '1'..='6') => {
                let i = c as usize - '1' as usize;
                self.set_tab(tab_order()[i]);
            }
            KeyCode::Char('s') => self.cycle_sort(),
            KeyCode::Enter => self.focus_detail(),
            KeyCode::Char('o') => self.reveal_request = self.current().map(|a| a.path.clone()),
            _ => {}
        }
    }

    /// `q`/`Ctrl+C`. 삭제 중이면 끝날 때까지 기다린다.
    fn request_quit(&mut self) {
        if self.deleting.is_some() {
            self.quit_after_delete = true;
            self.message = Some(StatusMessage::warn("삭제가 끝나면 종료해요…"));
        } else {
            self.should_quit = true;
        }
    }

    /// `d`: 선택이 있으면 확인 창을 연다.
    fn open_confirm(&mut self) {
        if self.deleting.is_some() {
            self.message = Some(StatusMessage::warn("삭제가 진행 중이에요"));
        } else if self.selected_items().next().is_some() {
            self.confirm_open = true;
        }
    }

    /// 확인 창의 키. `Enter`는 항상 휴지통이고, 영구 삭제는 `D`로만 한다.
    fn handle_confirm_key(&mut self, code: KeyCode) {
        let action = match code {
            KeyCode::Char('t') | KeyCode::Enter => Some(Action::Trash),
            KeyCode::Char('D') => Some(Action::Delete),
            KeyCode::Char('n') | KeyCode::Esc => None,
            _ => return,
        };
        self.confirm_open = false;
        if let Some(action) = action {
            let total = self.selected_items().count();
            let first = self.selected_items().next().map(|a| a.path.clone());
            if let Some(path) = first {
                self.delete_request = Some(action);
                self.last_action = Some(action);
                self.deleting = Some(DeleteProgress {
                    index: 0,
                    total,
                    path,
                });
            }
        }
    }

    /// 지울 항목 (선택된 것, 목록 순서).
    pub fn delete_targets(&self) -> Vec<Target> {
        self.selected_items()
            .map(|a| Target {
                path: a.path.clone(),
                kind: a.kind,
                bytes: a.bytes,
            })
            .collect()
    }

    /// 확인 창 제목과 경고에 쓰는 (개수, 합계, 작업 중 개수).
    pub fn selection_summary(&self) -> (usize, u64, usize) {
        self.selected_items().fold((0, 0, 0), |(n, b, act), a| {
            (
                n + 1,
                b + a.bytes,
                act + usize::from(a.status == Status::Active),
            )
        })
    }

    /// 삭제 스레드에서 온 이벤트 하나를 반영한다.
    pub fn apply_delete(&mut self, event: DeleteEvent) {
        match event {
            DeleteEvent::Progress { index, total, path } => {
                self.deleting = Some(DeleteProgress { index, total, path })
            }
            DeleteEvent::Done(report) => self.finish_delete(report),
        }
    }

    fn finish_delete(&mut self, report: Report) {
        self.deleting = None;
        let n = report.done.len();
        let bytes = crate::scan::size::human(report.freed());
        let mut text = if report.dry_run {
            format!("(dry-run) 지웠을 항목: {n}개 · {bytes}")
        } else {
            let keep = self.current().map(|c| c.path.clone());
            let gone: HashSet<&PathBuf> = report.done.iter().map(|t| &t.path).collect();
            self.items.retain(|a| !gone.contains(&a.path));
            self.selected.retain(|p| !gone.contains(p));
            self.freed += report.freed();
            self.follow(keep, false);
            if n == 0 {
                "지운 항목 없음".to_string()
            } else {
                format!("✓ {n}개 · {bytes} {}", self.last_action_label())
            }
        };
        self.last_failures = report.failed;
        let warn = !self.last_failures.is_empty();
        if warn {
            text.push_str(&format!(
                " · ⚠ {}개 실패 — 자세히 보려면 ?",
                self.last_failures.len()
            ));
        }
        self.message = Some(StatusMessage { text, warn });
        if self.quit_after_delete {
            self.should_quit = true;
        }
    }

    fn last_action_label(&self) -> &'static str {
        match self.last_action {
            Some(Action::Delete) => "영구 삭제",
            _ => "휴지통으로 이동",
        }
    }

    /// 상세 패널에 포커스가 있을 때의 키. 처리했으면 `true`.
    fn handle_detail_key(&mut self, code: KeyCode) -> bool {
        let len = self.current().map_or(0, |a| a.top_children.len());
        match code {
            KeyCode::Enter | KeyCode::Esc => self.focus = Focus::List,
            KeyCode::Down | KeyCode::Char('j') => {
                self.child_cursor = (self.child_cursor + 1).min(len.saturating_sub(1))
            }
            KeyCode::Up | KeyCode::Char('k') => {
                self.child_cursor = self.child_cursor.saturating_sub(1)
            }
            KeyCode::Home | KeyCode::Char('g') => self.child_cursor = 0,
            KeyCode::End | KeyCode::Char('G') => self.child_cursor = len.saturating_sub(1),
            KeyCode::Char('o') => {
                // `기타`처럼 경로가 없는 항목이면 산출물 폴더를 보여준다.
                let current = self.current();
                self.reveal_request = current
                    .and_then(|a| a.top_children.get(self.child_cursor))
                    .and_then(|c| c.path.clone())
                    .or_else(|| current.map(|a| a.path.clone()));
            }
            _ => return false,
        }
        true
    }

    /// `Enter`: 상세 패널이 보이고 안쪽 크기가 있으면 그리로 포커스를 옮긴다.
    fn focus_detail(&mut self) {
        let has_children = self.current().is_some_and(|a| !a.top_children.is_empty());
        if self.detail_visible && has_children {
            self.focus = Focus::Detail;
            self.child_cursor = 0;
        }
    }

    /// 상세 패널에서 고른 하위 항목 (포커스가 있을 때만).
    pub fn focused_child(&self) -> Option<usize> {
        (self.focus == Focus::Detail).then_some(self.child_cursor)
    }

    /// 커서 행 선택 토글.
    fn toggle_current(&mut self) {
        let Some(path) = self.current().map(|a| a.path.clone()) else {
            return;
        };
        self.auto_select = false;
        if !self.selected.remove(&path) {
            self.selected.insert(path);
        }
    }

    /// 현재 탭의 오래된 항목을 모두 선택에 더한다.
    fn select_stale(&mut self) {
        self.auto_select = false;
        let stale: Vec<PathBuf> = self
            .visible()
            .into_iter()
            .map(|i| &self.items[i])
            .filter(|a| a.status == Status::Stale)
            .map(|a| a.path.clone())
            .collect();
        self.selected.extend(stale);
    }

    fn switch_tab(&mut self, delta: isize) {
        let tabs = tab_order();
        let now = tabs.iter().position(|&t| t == self.tab).unwrap_or(0);
        let next = (now as isize + delta).rem_euclid(tabs.len() as isize) as usize;
        self.set_tab(tabs[next]);
    }

    /// 탭을 바꾸면 목록 맨 위부터 보여준다.
    pub fn set_tab(&mut self, tab: Option<Kind>) {
        if self.tab == tab {
            return;
        }
        self.tab = tab;
        self.focus = Focus::List;
        self.cursor = 0;
        self.offset = 0;
        self.cursor_touched = false;
        self.clamp();
    }

    /// 정렬 기준을 바꾼다. 커서는 가리키던 항목을 따라간다.
    fn cycle_sort(&mut self) {
        let keep = self.current().map(|c| c.path.clone());
        self.sort = self.sort.next();
        let sort = self.sort;
        self.items.sort_by(|a, b| sort.compare(a, b));
        self.follow(keep, false);
    }

    fn move_by(&mut self, delta: isize) {
        let target = self.cursor.saturating_add_signed(delta);
        self.move_to(target);
    }

    fn move_to(&mut self, index: usize) {
        self.cursor_touched = true;
        self.cursor = index;
        self.clamp();
    }

    /// 커서를 목록 안으로, 화면을 커서가 보이도록 맞춘다.
    fn clamp(&mut self) {
        let len = self.visible().len();
        self.cursor = self.cursor.min(len.saturating_sub(1));
        if self.cursor < self.offset {
            self.offset = self.cursor;
        } else if self.cursor >= self.offset + self.viewport {
            self.offset = self.cursor + 1 - self.viewport;
        }
        self.offset = self.offset.min(len.saturating_sub(self.viewport));
    }
}

/// 탭 순서: `All` 다음 종류들. 숫자 키 `1`~`6`과 같다.
pub fn tab_order() -> [Option<Kind>; 6] {
    [
        None,
        Some(Kind::ALL[0]),
        Some(Kind::ALL[1]),
        Some(Kind::ALL[2]),
        Some(Kind::ALL[3]),
        Some(Kind::ALL[4]),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Status;

    fn artifact(name: &str, bytes: u64) -> Artifact {
        Artifact {
            path: PathBuf::from(format!("/p/{name}/target")),
            kind: Kind::Target,
            bytes,
            top_children: vec![],
            project_modified: None,
            status: Status::Normal,
            rebuild: "cargo build".into(),
        }
    }

    fn app(n: usize) -> App {
        let mut a = App::new(SystemTime::UNIX_EPOCH, None, 3, 30, 0);
        a.set_items(
            (0..n)
                .map(|i| artifact(&i.to_string(), 1000 + i as u64))
                .collect(),
        );
        a.set_viewport(5);
        a
    }

    fn press(a: &mut App, code: KeyCode) {
        a.handle_key(KeyEvent::new(code, KeyModifiers::NONE));
    }

    #[test]
    fn sorted_by_size_and_min_size_filtered() {
        let mut a = App::new(SystemTime::UNIX_EPOCH, None, 3, 30, 500);
        a.set_items(vec![
            artifact("s", 100),
            artifact("m", 600),
            artifact("l", 900),
        ]);
        let sizes: Vec<u64> = a.items.iter().map(|x| x.bytes).collect();
        assert_eq!(sizes, [900, 600]);
    }

    #[test]
    fn cursor_moves_and_clamps() {
        let mut a = app(20);
        press(&mut a, KeyCode::Up);
        assert_eq!(a.cursor, 0);
        press(&mut a, KeyCode::Char('j'));
        press(&mut a, KeyCode::Down);
        assert_eq!(a.cursor, 2);
        press(&mut a, KeyCode::Char('k'));
        assert_eq!(a.cursor, 1);
        press(&mut a, KeyCode::Char('G'));
        assert_eq!(a.cursor, 19);
        press(&mut a, KeyCode::Down);
        assert_eq!(a.cursor, 19);
        press(&mut a, KeyCode::Char('g'));
        assert_eq!(a.cursor, 0);
    }

    #[test]
    fn paging_scrolls_viewport() {
        let mut a = app(20);
        press(&mut a, KeyCode::PageDown);
        assert_eq!(a.cursor, 4);
        assert_eq!(a.offset, 0);
        press(&mut a, KeyCode::PageDown);
        assert_eq!(a.cursor, 8);
        assert_eq!(a.offset, 4);
        press(&mut a, KeyCode::Char('G'));
        assert_eq!(a.offset, 15);
        press(&mut a, KeyCode::PageUp);
        assert_eq!(a.cursor, 15);
        assert_eq!(a.offset, 15);
        press(&mut a, KeyCode::Up);
        assert_eq!(a.offset, 14);
    }

    #[test]
    fn viewport_growth_pulls_offset_back() {
        let mut a = app(10);
        press(&mut a, KeyCode::Char('G'));
        assert_eq!(a.offset, 5);
        a.set_viewport(30);
        assert_eq!(a.offset, 0);
        assert_eq!(a.cursor, 9);
    }

    #[test]
    fn empty_list_is_safe() {
        let mut a = app(0);
        press(&mut a, KeyCode::Down);
        press(&mut a, KeyCode::PageDown);
        press(&mut a, KeyCode::Char('G'));
        assert_eq!((a.cursor, a.offset), (0, 0));
        assert!(a.current().is_none());
    }

    #[test]
    fn quit_keys() {
        let mut a = app(1);
        press(&mut a, KeyCode::Char('q'));
        assert!(a.should_quit);
        let mut a = app(1);
        a.handle_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL));
        assert!(a.should_quit);
    }
}

#[cfg(test)]
mod scan_event_tests {
    use super::*;
    use crate::model::Status;

    fn artifact(name: &str, bytes: u64) -> Artifact {
        Artifact {
            path: PathBuf::from(format!("/p/{name}")),
            kind: Kind::Target,
            bytes,
            top_children: vec![],
            project_modified: None,
            status: Status::Normal,
            rebuild: "cargo build".into(),
        }
    }

    fn names(app: &App) -> Vec<String> {
        app.items
            .iter()
            .map(|a| a.path.file_name().unwrap().to_string_lossy().into_owned())
            .collect()
    }

    fn scanning_app() -> App {
        let mut app = App::new(SystemTime::UNIX_EPOCH, None, 3, 30, 10);
        app.set_viewport(3);
        app.start_scan(1, SystemTime::UNIX_EPOCH);
        app
    }

    #[test]
    fn found_events_keep_size_order() {
        let mut app = scanning_app();
        for (n, b) in [("b", 200), ("d", 50), ("a", 300), ("c", 100), ("tiny", 5)] {
            app.apply(ScanEvent::Found(artifact(n, b)));
        }
        assert_eq!(names(&app), ["a", "b", "c", "d"]);
    }

    #[test]
    fn duplicate_paths_ignored() {
        let mut app = scanning_app();
        app.apply(ScanEvent::Found(artifact("a", 100)));
        app.apply(ScanEvent::Found(artifact("a", 100)));
        assert_eq!(app.items.len(), 1);
    }

    #[test]
    fn cursor_follows_item_when_bigger_one_arrives() {
        let mut app = scanning_app();
        app.apply(ScanEvent::Found(artifact("b", 200)));
        app.apply(ScanEvent::Found(artifact("c", 100)));
        app.handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
        assert_eq!(app.current().unwrap().path, PathBuf::from("/p/c"));
        app.apply(ScanEvent::Found(artifact("a", 300)));
        assert_eq!(app.current().unwrap().path, PathBuf::from("/p/c"));
        assert_eq!(app.cursor, 2);
        // 작은 항목이 아래에 들어와도 그대로.
        app.apply(ScanEvent::Found(artifact("d", 50)));
        assert_eq!(app.current().unwrap().path, PathBuf::from("/p/c"));
    }

    #[test]
    fn untouched_cursor_stays_on_top() {
        let mut app = scanning_app();
        app.apply(ScanEvent::Found(artifact("c", 100)));
        app.apply(ScanEvent::Found(artifact("b", 200)));
        app.apply(ScanEvent::Found(artifact("a", 300)));
        assert_eq!((app.cursor, app.offset), (0, 0));
        assert_eq!(app.current().unwrap().path, PathBuf::from("/p/a"));
    }

    #[test]
    fn view_scrolls_with_cursor_on_insert_above() {
        let mut app = scanning_app();
        for (n, b) in [("e", 50), ("f", 40), ("g", 30), ("h", 20)] {
            app.apply(ScanEvent::Found(artifact(n, b)));
        }
        app.handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
        let row_on_screen = app.cursor - app.offset;
        app.apply(ScanEvent::Found(artifact("a", 900)));
        app.apply(ScanEvent::Found(artifact("b", 800)));
        assert_eq!(app.current().unwrap().path, PathBuf::from("/p/f"));
        assert_eq!(app.cursor - app.offset, row_on_screen);
    }

    #[test]
    fn progress_done_and_errors() {
        let mut app = scanning_app();
        assert!(app.is_scanning());
        app.apply(ScanEvent::Progress { dirs: 500 });
        app.apply(ScanEvent::Error {
            path: PathBuf::from("/x"),
            message: "denied".into(),
        });
        assert_eq!(app.scan.dirs, 500);
        assert_eq!(app.scan.errors, 1);
        app.apply(ScanEvent::Done {
            dirs: 812,
            elapsed: Duration::from_millis(1500),
        });
        assert!(!app.is_scanning());
        assert_eq!(app.scan.dirs, 812);
    }

    #[test]
    fn rescan_key_and_reset() {
        let mut app = scanning_app();
        app.apply(ScanEvent::Found(artifact("a", 300)));
        app.selected.insert(PathBuf::from("/p/a"));
        app.freed = 42;
        app.handle_key(KeyEvent::new(KeyCode::Char('R'), KeyModifiers::SHIFT));
        assert!(app.rescan_requested);
        app.start_scan(2, SystemTime::UNIX_EPOCH);
        assert!(!app.rescan_requested);
        assert!(app.items.is_empty() && app.selected.is_empty());
        assert_eq!(app.scan.roots, 2);
        assert!(app.is_scanning());
        assert_eq!(app.freed, 42);
    }
}

#[cfg(test)]
mod selection_tests {
    use super::*;
    use std::time::Duration;

    const DAY: u64 = 86_400;

    fn now() -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1000 * DAY)
    }

    fn item(name: &str, kind: Kind, bytes: u64, age: Option<u64>) -> Artifact {
        let status = match age {
            Some(0..=3) => Status::Active,
            Some(31..) => Status::Stale,
            _ => Status::Normal,
        };
        Artifact {
            path: PathBuf::from(format!("/p/{name}")),
            kind,
            bytes,
            top_children: vec![],
            project_modified: age.map(|d| now() - Duration::from_secs(d * DAY)),
            status,
            rebuild: String::new(),
        }
    }

    fn app() -> App {
        let mut app = App::new(now(), None, 3, 30, 0);
        app.set_viewport(10);
        app.start_scan(1, now());
        for a in [
            item("big-stale", Kind::Target, 900, Some(60)),
            item("mid-active", Kind::NodeModules, 500, Some(1)),
            item("small-stale", Kind::NodeModules, 100, Some(45)),
            item("normal", Kind::Venv, 300, Some(10)),
            item("unknown", Kind::Target, 50, None),
        ] {
            app.apply(ScanEvent::Found(a));
        }
        app
    }

    fn press(app: &mut App, code: KeyCode) {
        app.handle_key(KeyEvent::new(code, KeyModifiers::NONE));
    }

    fn sel(app: &App) -> Vec<String> {
        let mut v: Vec<String> = app
            .selected
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }

    fn order(app: &App) -> Vec<String> {
        app.visible()
            .into_iter()
            .map(|i| {
                app.items[i]
                    .path
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect()
    }

    #[test]
    fn stale_items_preselected_during_scan() {
        let app = app();
        assert_eq!(sel(&app), ["big-stale", "small-stale"]);
    }

    #[test]
    fn manual_change_stops_auto_select() {
        let mut app = app();
        press(&mut app, KeyCode::Char('x'));
        assert!(app.selected.is_empty());
        app.apply(ScanEvent::Found(item(
            "late-stale",
            Kind::Target,
            10,
            Some(90),
        )));
        assert!(app.selected.is_empty());
    }

    #[test]
    fn space_toggles_cursor_row() {
        let mut app = app();
        press(&mut app, KeyCode::Char(' ')); // big-stale 해제
        press(&mut app, KeyCode::Down);
        press(&mut app, KeyCode::Char(' ')); // mid-active 선택
        assert_eq!(sel(&app), ["mid-active", "small-stale"]);
        let total: u64 = app.selected_items().map(|a| a.bytes).sum();
        assert_eq!(total, 600);
    }

    #[test]
    fn select_stale_uses_current_tab() {
        let mut app = app();
        press(&mut app, KeyCode::Char('x'));
        press(&mut app, KeyCode::Char('3')); // node_modules
        press(&mut app, KeyCode::Char('a'));
        assert_eq!(sel(&app), ["small-stale"]);
    }

    #[test]
    fn tabs_filter_and_cycle() {
        let mut app = app();
        assert_eq!(app.visible().len(), 5);
        press(&mut app, KeyCode::Tab);
        assert_eq!(app.tab, Some(Kind::Target));
        assert_eq!(order(&app), ["big-stale", "unknown"]);
        assert_eq!(app.total(app.tab), 950);
        press(&mut app, KeyCode::BackTab);
        press(&mut app, KeyCode::BackTab);
        assert_eq!(app.tab, Some(Kind::Next));
        assert!(app.visible().is_empty());
        assert!(app.current().is_none());
        press(&mut app, KeyCode::Tab);
        assert_eq!(app.tab, None);
        press(&mut app, KeyCode::Char('4'));
        assert_eq!(app.tab, Some(Kind::Venv));
        assert_eq!(order(&app), ["normal"]);
    }

    #[test]
    fn tab_switch_resets_cursor() {
        let mut app = app();
        press(&mut app, KeyCode::Char('G'));
        press(&mut app, KeyCode::Char('2'));
        assert_eq!(app.cursor, 0);
    }

    #[test]
    fn sort_cycles_and_cursor_follows() {
        let mut app = app();
        press(&mut app, KeyCode::Down); // mid-active
        press(&mut app, KeyCode::Char('s'));
        assert_eq!(app.sort, SortKey::Oldest);
        assert_eq!(
            order(&app),
            [
                "big-stale",
                "small-stale",
                "normal",
                "mid-active",
                "unknown"
            ]
        );
        assert_eq!(app.current().unwrap().path, PathBuf::from("/p/mid-active"));
        press(&mut app, KeyCode::Char('s'));
        assert_eq!(app.sort, SortKey::Path);
        assert_eq!(
            order(&app),
            [
                "big-stale",
                "mid-active",
                "normal",
                "small-stale",
                "unknown"
            ]
        );
        assert_eq!(app.current().unwrap().path, PathBuf::from("/p/mid-active"));
        press(&mut app, KeyCode::Char('s'));
        assert_eq!(app.sort, SortKey::Size);
    }

    #[test]
    fn insert_respects_current_sort() {
        let mut app = app();
        press(&mut app, KeyCode::Char('s'));
        press(&mut app, KeyCode::Char('s')); // 경로순
        app.apply(ScanEvent::Found(item("aaa", Kind::Target, 1, Some(5))));
        assert_eq!(order(&app)[0], "aaa");
    }
}

#[cfg(test)]
mod detail_tests {
    use super::*;

    fn with_children() -> App {
        let mut app = App::new(SystemTime::UNIX_EPOCH, None, 3, 30, 0);
        app.set_viewport(10);
        let child = |n: &str, b: u64, p: Option<&str>| Child {
            name: n.into(),
            bytes: b,
            path: p.map(PathBuf::from),
        };
        app.set_items(vec![
            Artifact {
                path: PathBuf::from("/p/a/target"),
                kind: Kind::Target,
                bytes: 900,
                top_children: vec![
                    child("debug", 600, Some("/p/a/target/debug")),
                    child("release", 200, Some("/p/a/target/release")),
                    child("기타", 100, None),
                ],
                project_modified: None,
                status: Status::Normal,
                rebuild: String::new(),
            },
            Artifact {
                path: PathBuf::from("/p/b/.next"),
                kind: Kind::Next,
                bytes: 100,
                top_children: vec![],
                project_modified: None,
                status: Status::Normal,
                rebuild: String::new(),
            },
        ]);
        app
    }

    fn press(app: &mut App, code: KeyCode) {
        app.handle_key(KeyEvent::new(code, KeyModifiers::NONE));
    }

    #[test]
    fn enter_toggles_detail_focus() {
        let mut app = with_children();
        press(&mut app, KeyCode::Enter);
        assert_eq!(app.focus, Focus::Detail);
        press(&mut app, KeyCode::Down);
        press(&mut app, KeyCode::Down);
        press(&mut app, KeyCode::Down);
        assert_eq!(app.child_cursor, 2);
        assert_eq!(app.cursor, 0, "목록 커서는 그대로");
        press(&mut app, KeyCode::Enter);
        assert_eq!(app.focus, Focus::List);
        press(&mut app, KeyCode::Enter);
        press(&mut app, KeyCode::Esc);
        assert_eq!(app.focus, Focus::List);
    }

    #[test]
    fn enter_ignored_without_children_or_hidden_detail() {
        let mut app = with_children();
        press(&mut app, KeyCode::Down); // .next, 하위 없음
        press(&mut app, KeyCode::Enter);
        assert_eq!(app.focus, Focus::List);

        let mut app = with_children();
        app.set_detail_visible(false);
        press(&mut app, KeyCode::Enter);
        assert_eq!(app.focus, Focus::List);
    }

    #[test]
    fn hiding_detail_returns_focus() {
        let mut app = with_children();
        press(&mut app, KeyCode::Enter);
        app.set_detail_visible(false);
        assert_eq!(app.focus, Focus::List);
    }

    #[test]
    fn reveal_requests() {
        let mut app = with_children();
        press(&mut app, KeyCode::Char('o'));
        assert_eq!(
            app.reveal_request.take(),
            Some(PathBuf::from("/p/a/target"))
        );
        press(&mut app, KeyCode::Enter);
        press(&mut app, KeyCode::Down);
        press(&mut app, KeyCode::Char('o'));
        assert_eq!(
            app.reveal_request.take(),
            Some(PathBuf::from("/p/a/target/release"))
        );
        press(&mut app, KeyCode::Char('G')); // 기타: 경로 없음 → 산출물 폴더
        press(&mut app, KeyCode::Char('o'));
        assert_eq!(
            app.reveal_request.take(),
            Some(PathBuf::from("/p/a/target"))
        );
    }

    #[test]
    fn other_keys_still_work_in_detail_focus() {
        let mut app = with_children();
        press(&mut app, KeyCode::Enter);
        press(&mut app, KeyCode::Char(' '));
        assert!(app.selected.contains(&PathBuf::from("/p/a/target")));
        press(&mut app, KeyCode::Tab);
        assert_eq!(app.focus, Focus::List);
    }
}

#[cfg(test)]
mod delete_flow_tests {
    use super::*;

    fn art(name: &str, bytes: u64, status: Status) -> Artifact {
        Artifact {
            path: PathBuf::from(format!("/p/{name}/target")),
            kind: Kind::Target,
            bytes,
            top_children: vec![],
            project_modified: None,
            status,
            rebuild: String::new(),
        }
    }

    fn app() -> App {
        let mut app = App::new(SystemTime::UNIX_EPOCH, None, 3, 30, 0);
        app.set_viewport(10);
        app.start_scan(1, SystemTime::UNIX_EPOCH);
        for a in [
            art("a", 300, Status::Stale),
            art("b", 200, Status::Active),
            art("c", 100, Status::Normal),
        ] {
            app.apply(ScanEvent::Found(a));
        }
        app.selected.insert(PathBuf::from("/p/b/target"));
        app
    }

    fn press(app: &mut App, code: KeyCode) {
        app.handle_key(KeyEvent::new(code, KeyModifiers::NONE));
    }

    fn done(app: &App, names: &[&str], failed: &[&str], dry_run: bool) -> Report {
        Report {
            dry_run,
            done: names
                .iter()
                .map(|n| {
                    let a = app
                        .items
                        .iter()
                        .find(|a| a.path.ends_with(format!("{n}/target")))
                        .unwrap();
                    Target {
                        path: a.path.clone(),
                        kind: a.kind,
                        bytes: a.bytes,
                    }
                })
                .collect(),
            failed: failed
                .iter()
                .map(|n| (PathBuf::from(format!("/p/{n}/target")), "이유".to_string()))
                .collect(),
        }
    }

    #[test]
    fn d_opens_confirm_only_with_selection() {
        let mut app = app();
        assert_eq!(app.selection_summary(), (2, 500, 1));
        press(&mut app, KeyCode::Char('d'));
        assert!(app.confirm_open);
        press(&mut app, KeyCode::Char('n'));
        assert!(!app.confirm_open);
        assert!(app.delete_request.is_none());

        press(&mut app, KeyCode::Char('x'));
        press(&mut app, KeyCode::Char('d'));
        assert!(!app.confirm_open);
    }

    #[test]
    fn confirm_keys_choose_action() {
        for (key, want) in [
            (KeyCode::Char('t'), Some(Action::Trash)),
            (KeyCode::Enter, Some(Action::Trash)),
            (KeyCode::Char('D'), Some(Action::Delete)),
            (KeyCode::Esc, None),
        ] {
            let mut app = app();
            press(&mut app, KeyCode::Char('d'));
            press(&mut app, key);
            assert!(!app.confirm_open);
            assert_eq!(app.delete_request, want, "{key:?}");
            assert_eq!(app.deleting.is_some(), want.is_some());
        }
    }

    #[test]
    fn other_keys_ignored_while_confirm_open() {
        let mut app = app();
        press(&mut app, KeyCode::Char('d'));
        press(&mut app, KeyCode::Char('q'));
        press(&mut app, KeyCode::Char('x'));
        press(&mut app, KeyCode::Down);
        assert!(app.confirm_open && !app.should_quit);
        assert_eq!(app.selected.len(), 2);
        assert_eq!(app.cursor, 0);
    }

    #[test]
    fn targets_are_selected_items() {
        let app = app();
        let paths: Vec<_> = app.delete_targets().into_iter().map(|t| t.path).collect();
        assert_eq!(
            paths,
            [PathBuf::from("/p/a/target"), PathBuf::from("/p/b/target")]
        );
        assert!(app.found.contains(&PathBuf::from("/p/c/target")));
    }

    #[test]
    fn finished_delete_updates_list_and_freed() {
        let mut app = app();
        press(&mut app, KeyCode::Char('d'));
        press(&mut app, KeyCode::Char('t'));
        let report = done(&app, &["a"], &["b"], false);
        app.apply_delete(DeleteEvent::Done(report));
        assert!(app.deleting.is_none());
        assert_eq!(app.items.len(), 2);
        assert_eq!(app.freed, 300);
        assert_eq!(app.total(None), 300);
        assert!(!app.selected.contains(&PathBuf::from("/p/a/target")));
        assert!(app.selected.contains(&PathBuf::from("/p/b/target")));
        let m = app.message.clone().unwrap();
        assert!(m.warn);
        assert_eq!(
            m.text,
            "✓ 1개 · 300 B 휴지통으로 이동 · ⚠ 1개 실패 — 자세히 보려면 ?"
        );
        assert_eq!(app.last_failures.len(), 1);
    }

    #[test]
    fn permanent_delete_message() {
        let mut app = app();
        press(&mut app, KeyCode::Char('d'));
        press(&mut app, KeyCode::Char('D'));
        let report = done(&app, &["a", "b"], &[], false);
        app.apply_delete(DeleteEvent::Done(report));
        let m = app.message.unwrap();
        assert!(!m.warn);
        assert_eq!(m.text, "✓ 2개 · 500 B 영구 삭제");
    }

    #[test]
    fn dry_run_keeps_list() {
        let mut app = app();
        press(&mut app, KeyCode::Char('d'));
        press(&mut app, KeyCode::Char('t'));
        let report = done(&app, &["a", "b"], &[], true);
        app.apply_delete(DeleteEvent::Done(report));
        assert_eq!(app.items.len(), 3);
        assert_eq!(app.freed, 0);
        assert_eq!(
            app.message.unwrap().text,
            "(dry-run) 지웠을 항목: 2개 · 500 B"
        );
    }

    #[test]
    fn quit_waits_for_delete() {
        let mut app = app();
        press(&mut app, KeyCode::Char('d'));
        press(&mut app, KeyCode::Char('t'));
        press(&mut app, KeyCode::Char('q'));
        assert!(!app.should_quit);
        assert!(app.quit_after_delete);
        press(&mut app, KeyCode::Char('R'));
        assert!(!app.rescan_requested);
        press(&mut app, KeyCode::Char('d'));
        assert!(!app.confirm_open);
        app.apply_delete(DeleteEvent::Progress {
            index: 1,
            total: 2,
            path: PathBuf::from("/p/b/target"),
        });
        assert_eq!(app.deleting.as_ref().unwrap().index, 1);
        let report = done(&app, &["a"], &[], false);
        app.apply_delete(DeleteEvent::Done(report));
        assert!(app.should_quit);
    }

    #[test]
    fn rescan_forgets_found() {
        let mut app = app();
        app.start_scan(1, SystemTime::UNIX_EPOCH);
        assert!(app.found.is_empty());
    }
}

#[cfg(test)]
mod help_tests {
    use super::*;

    #[test]
    fn question_mark_opens_and_any_key_closes() {
        let mut app = App::new(SystemTime::UNIX_EPOCH, None, 3, 30, 0);
        app.handle_key(KeyEvent::new(KeyCode::Char('?'), KeyModifiers::SHIFT));
        assert!(app.help_open);
        app.handle_key(KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE));
        assert!(!app.help_open);
        assert!(!app.should_quit, "도움말을 닫는 q는 종료하지 않는다");
        app.handle_key(KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE));
        assert!(app.should_quit);
    }
}
