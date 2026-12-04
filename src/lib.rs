//! sweep: 개발 프로젝트의 빌드 산출물·의존성 폴더를 찾아 정리하는 TUI.
//!
//! 바이너리(`main.rs`)와 테스트가 같은 모듈을 쓰도록 라이브러리로 묶는다.

pub mod app;
pub mod config;
pub mod delete;
pub mod model;
pub mod scan;
pub mod ui;
