//! 앱 상태와 키 입력 처리. 렌더링 코드는 없다 (`ui/`가 이 상태를 읽어서 그린다).

use std::cmp::Ordering;
use std::collections::HashSet;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use crate::model::{Artifact, Kind, ScanEvent};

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
    /// 크기 큰 순으로 정렬된 전체 항목 (`min_size` 이상만).
    pub items: Vec<Artifact>,
    /// 보이는 목록 안에서의 커서 위치.
    pub cursor: usize,
    /// 목록 맨 위에 보이는 행.
    pub offset: usize,
    /// 사용자가 커서를 움직였는지. 움직이기 전에는 스캔 중에도 커서가 맨 위(가장 큰 항목)에 머문다.
    pub cursor_touched: bool,
    /// 목록에 한 번에 보이는 행 수. 메인 루프가 터미널 크기로 정해 준다.
    pub viewport: usize,
    pub selected: HashSet<PathBuf>,
    /// `None`이면 `All` 탭.
    pub tab: Option<Kind>,
    pub scan: ScanInfo,
    /// 이번 세션에서 확보한 바이트.
    pub freed: u64,
    /// 상태줄 왼쪽에 보여줄 마지막 동작 결과.
    pub message: Option<String>,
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
            cursor: 0,
            offset: 0,
            cursor_touched: false,
            viewport: 10,
            selected: HashSet::new(),
            tab: None,
            scan: ScanInfo::default(),
            freed: 0,
            message: None,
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
        self.selected.clear();
        self.cursor = 0;
        self.offset = 0;
        self.cursor_touched = false;
        self.scan = ScanInfo {
            roots,
            ..ScanInfo::default()
        };
        self.message = None;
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
        if a.bytes < self.min_size || self.items.iter().any(|x| x.path == a.path) {
            return;
        }
        let keep = self
            .current()
            .filter(|_| self.cursor_touched)
            .map(|c| c.path.clone());
        let at = self
            .items
            .partition_point(|x| compare(x, &a) != Ordering::Greater);
        self.items.insert(at, a);
        self.follow(keep);
    }

    /// `path` 항목이 보이면 커서를 그리로 옮긴다.
    fn follow(&mut self, path: Option<PathBuf>) {
        if let Some(path) = path {
            if let Some(pos) = self
                .visible()
                .iter()
                .position(|&i| self.items[i].path == path)
            {
                // 커서가 화면에서 같은 줄에 머물도록 위쪽 삽입만큼 화면도 내린다.
                if pos > self.cursor {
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
        self.items.sort_by(compare);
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

    pub fn handle_key(&mut self, key: KeyEvent) {
        if key.kind == KeyEventKind::Release {
            return;
        }
        let page = self.viewport.saturating_sub(1).max(1);
        match key.code {
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.should_quit = true
            }
            KeyCode::Char('q') => self.should_quit = true,
            KeyCode::Down | KeyCode::Char('j') => self.move_by(1),
            KeyCode::Up | KeyCode::Char('k') => self.move_by(-1),
            KeyCode::PageDown => self.move_by(page as isize),
            KeyCode::PageUp => self.move_by(-(page as isize)),
            KeyCode::Home | KeyCode::Char('g') => self.move_to(0),
            KeyCode::End | KeyCode::Char('G') => self.move_to(usize::MAX),
            KeyCode::Char('R') => self.rescan_requested = true,
            _ => {}
        }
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

/// 목록 순서: 크기 큰 순, 같으면 경로순.
fn compare(a: &Artifact, b: &Artifact) -> Ordering {
    b.bytes.cmp(&a.bytes).then_with(|| a.path.cmp(&b.path))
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
