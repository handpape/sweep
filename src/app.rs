//! 앱 상태와 키 입력 처리. 렌더링 코드는 없다 (`ui/`가 이 상태를 읽어서 그린다).

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use crate::model::{Artifact, Kind};

/// 스캔 진행 상태 (헤더에 표시).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ScanInfo {
    pub roots: usize,
    pub dirs: u64,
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
            should_quit: false,
        }
    }

    /// 스캔 결과를 통째로 넣는다. 작은 항목은 빼고 크기순으로 정렬한다.
    pub fn set_items(&mut self, items: Vec<Artifact>) {
        self.items = items
            .into_iter()
            .filter(|a| a.bytes >= self.min_size)
            .collect();
        self.items
            .sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.path.cmp(&b.path)));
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
            _ => {}
        }
    }

    fn move_by(&mut self, delta: isize) {
        let target = self.cursor.saturating_add_signed(delta);
        self.move_to(target);
    }

    fn move_to(&mut self, index: usize) {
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
