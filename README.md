# aterm

agentlab용 터미널 환경

[개발 명세서 0호](statement_0.md)를 구현한 Debian 콘솔용 터미널입니다. Rust가 대화, 명령, 편집, PTY와 상태를 관리합니다. [화면 모듈](native/display.c)은 SDL3 KMSDRM, SDL Renderer, FreeType, HarfBuzz와 SDL3_image를 사용합니다. 한글 두벌식 입력은 libhangul이 처리합니다.

## Debian에 설치

Debian 13 이상에서 sudo 권한이 있는 일반 계정으로 아래 한 줄을 실행하세요. 저장소를 클론할 필요가 없습니다. Bash, curl, tar, 인터넷, systemd, KMS/DRM 그래픽 장치와 모니터가 필요합니다.

**다음 부팅부터 tty1에서 이 사용자로 암호 입력 없이 agentlab을 시작합니다.** 기기에 접근하는 사람은 이 계정의 파일과 로그인된 서비스를 사용할 수 있습니다. 전용 기기와 전용 계정을 권장합니다.

```bash
curl -fsSL https://raw.githubusercontent.com/kveloper/aterm/main/install.sh | bash
```

안내가 나오면 `agentlab`을 입력하고 sudo 암호 요청에 응답합니다. 설치가 끝나면 재부팅하세요. 에이전트 계정 로그인은 첫 실행 때 진행합니다.

- [설치 스크립트](install.sh)가 GitHub `main`의 소스와 폰트를 홈 디렉터리의 임시 폴더로 내려받습니다. 설치가 끝나거나 실패하면 해당 폴더를 정리합니다.
- [Debian 설치 단계](scripts/install-debian.sh)에서 의존성을 설치하고 테스트와 릴리스 빌드를 수행합니다. 빠진 에이전트 CLI는 npm으로 사용자 홈의 `.local`에 설치합니다.
- 실행 파일과 폰트를 `/usr/local`에 설치하고 기존 사용자 설정은 유지합니다. [서비스](systemd/agentlab.service.in)는 홈 디렉터리에서 실행되며 video, render, input, audio, netdev 그룹 권한을 사용합니다.
- NetworkManager와 agentlab을 활성화하고 기본 부팅 대상을 `multi-user.target`으로 바꿉니다. 기존 대상은 `/var/lib/agentlab/default-target`에 보관합니다. 데스크톱 패키지는 유지되며 설치가 끝나도 자동 재부팅하지 않습니다.
- 같은 스크립트로 재설치할 수 있습니다. 기존 패키지를 제거해야 하는 충돌이 있으면 APT가 중단합니다. Wi-Fi 장치는 NetworkManager가 관리해야 합니다.

### 로컬 저장소에서 빌드

이미 소스가 있는 경우 저장소에서 `bash install.sh`를 실행하면 로컬 파일로 설치합니다. 부팅 설정 없이 컴파일과 테스트만 하려면 아래 명령을 사용합니다. 빌드 패키지와 테스트용 MuPDF는 설치합니다.

```bash
bash install.sh --build-only
```

그래픽 세션이 DRM 장치를 사용하지 않는 로컬 가상 콘솔에서 직접 실행할 수도 있습니다. 이 경우 계정에 DRM 및 입력 장치 권한이 있어야 하며 사용하는 기능의 실행 도구를 별도로 준비해야 합니다.

```bash
SDL_VIDEO_DRIVER=kmsdrm ./target/release/agentlab
```

### 복구

`!quit`으로 종료하고 Ctrl+Alt+F2에서 로그인하거나 다른 콘솔로 접속합니다. 설치 시 저장된 [복구 스크립트](scripts/restore.sh)를 실행한 뒤 재부팅하면 이전 부팅 대상과 tty1 로그인으로 돌아갑니다. 인터넷이나 저장소는 필요하지 않습니다. 설치한 패키지, NetworkManager, 실행 파일 및 사용자 기록은 그대로 둡니다.

```bash
bash /usr/local/share/agentlab/restore.sh
```

시작 실패 원인은 `journalctl -b -u agentlab.service`에서 확인할 수 있습니다. 화면이 뜨지 않으면 다른 세션이 DRM 장치를 점유했는지, 카드 드라이버가 KMS를 지원하는지 확인하세요.

## 첫 실행과 대화

인터넷에 연결되면 원하는 서비스를 묻습니다. “코덱스에 로그인해 줘” 또는 “클로드에 로그인해 줘”라고 답하세요. 화면에 표시되는 인증 주소를 다른 기기에서 열어 로그인을 완료할 수 있습니다. 로그인 암호나 인증 코드를 일반 대화에 입력하지 마세요.

원하는 결과를 평소 말하듯 입력합니다. 예를 들어 “사진 폴더에 있는 바다 사진을 전체 화면으로 보여 줘”, “오늘 회의 메모를 편집하고 싶어”, “발표 자료를 열어 줘”, “클로드로 바꿔 줘”처럼 요청할 수 있습니다. 종료할 때는 “앱 종료해 줘”라고 입력합니다.

앱은 최종 답변만 표시합니다. 작업을 실행하기 전에는 목적과 변경 사항을 설명하고 필요한 승인을 받습니다. “네” 또는 “아니요”로 답하세요. 에이전트가 작성한 설명을 보고 예상과 다르거나 모호하면 거절하세요. 관리 권한 인증이 필요한 경우 숨김 입력 표시를 확인하고 해당 Debian 계정의 암호를 입력합니다. 실행 결과를 에이전트에게 보내는 것은 별도로 확인합니다. 결과에 개인 정보가 포함될 수 있으므로 필요한 경우에만 허용하세요.

### 네트워크

유선 연결은 NetworkManager와 리눅스의 실제 장치 상태 및 IPv4·IPv6 기본 경로를 함께 확인합니다. 연결 이름이 없으면 “이더넷 (장치 이름)”으로 표시합니다. 케이블만 연결되고 기본 경로가 없으면 “로컬”로 표시합니다. 기본 경로는 네트워크 연결 여부를 나타내며 개별 외부 서비스의 접속을 보장하지 않습니다.

연결이 없으면 주변 와이파이를 찾습니다. 연결할 이름이나 번호를 입력하고, 비밀번호를 물으면 전용 입력란에 입력하세요. “다시 찾아줘” 또는 “취소”라고 답할 수도 있습니다. 로그인하기 전에도 “와이파이 찾아 줘”라고 요청할 수 있습니다.

### 입력과 파일 보기

- 한/영, 오른쪽 Alt 또는 Shift+Space로 한글과 영문을 전환합니다. 숨김 입력은 영문으로 시작하고 끝나면 원래 입력 모드로 돌아갑니다.
- 편집기는 입력을 멈추면 자동 저장합니다. Esc로 저장하고 돌아갑니다. 파일이 외부에서 바뀐 경우 저장을 중단합니다.
- 이미지나 문서를 전체 화면으로 보는 중에는 Esc로 돌아갑니다. PDF, MD, DOC, DOCX는 방향키로 페이지를 넘깁니다.
- 영상은 ←/→로 5초, ↑/↓로 60초 이동합니다. Space로 재생·정지, Backspace로 처음 이동, Enter로 경과 시간과 전체 길이 표시, Esc로 종료합니다.
- 음량 키 또는 Alt와 방향키 위아래로 소리를 조정합니다. 키보드가 Fn 조합을 음량 키로 전달하는 경우에도 동작합니다.

## 설정과 기록

[기본 설정](config.toml)은 사용자 홈의 `.config/agentlab/config.toml`에 복사됩니다. 설정을 변경한 뒤 “설정 다시 읽어 줘”라고 요청할 수 있습니다.

`~/.config/agentlab/history.sqlite3`에 대화와 선택한 에이전트, 사용량을 저장합니다. 대화는 평문이며 해당 서비스의 최근 대화만 전달합니다. 내부 작업의 원문과 실행 로그는 새 대화 기록에 저장하지 않습니다. 하단의 Codex와 Claude 사용량은 이 앱에서 받은 응답의 누적 토큰 수입니다. t, kt, Mt는 각각 1개, 천 개, 백만 개 단위입니다.

## 검증

```bash
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
SDL_VIDEO_DRIVER=dummy cargo test --locked -- --include-ignored
cargo build --release --locked
shellcheck install.sh scripts/*.sh tests/*.sh
bash tests/installer.sh
```

가상 화면 테스트는 저장소 폰트와 `mutool`을 이용해 한글 편집, 승인 화면, 이미지 크기, 2페이지 문서 전환과 화면 재초기화를 검사합니다. 실제 Debian 기기에서는 재부팅 후 tty1 출력, tty2 복구, Wi-Fi 연결, 두 계정 로그인, 음량과 mpv의 DRM 반환을 별도로 확인하세요.
