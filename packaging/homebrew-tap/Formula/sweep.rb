# handpape/homebrew-tap 의 Formula/sweep.rb 원본 (템플릿).
# 버전 · sha256 자리표시(밑줄 둘로 감싼 이름)는 packaging/release.sh 가 릴리스 때 채운다.
# 미리 빌드한 실행 파일(GitHub 릴리스, .github/workflows/release.yml)을 받으므로 Rust 빌드가 없다.
class Sweep < Formula
  desc "Find and clean build folders: target, node_modules, .venv, DerivedData"
  homepage "https://github.com/handpape/sweep"
  license "MIT"

  depends_on :macos

  # on_arm/on_intel 안에 url 을 두면 brew audit 가 막는다 → if 로 나눈다
  if Hardware::CPU.arm?
    url "https://github.com/handpape/sweep/releases/download/v__VERSION__/sweep-v__VERSION__-aarch64-apple-darwin.tar.gz"
    sha256 "__ARM_SHA256__"
  else
    url "https://github.com/handpape/sweep/releases/download/v__VERSION__/sweep-v__VERSION__-x86_64-apple-darwin.tar.gz"
    sha256 "__INTEL_SHA256__"
  end

  def install
    bin.install "sweep"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/sweep --version")
  end
end
