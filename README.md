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

## 첫 실행과 조작

인터넷이 끊기면 Wi-Fi 목록이 열립니다. ↑/↓ 또는 W/S로 선택하고 Enter로 연결합니다. 암호는 가려서 표시하고 nmcli 표준 입력으로 전달합니다. R은 재검색, Esc는 건너뛰기입니다. 연결 확인에는 NetworkManager를 사용하며 상태가 불분명하면 1.1.1.1 또는 8.8.8.8의 TCP 443 연결을 확인합니다.

연결 후 Codex 또는 Claude Code를 선택합니다. [Codex](https://developers.openai.com/codex/auth/)는 기기 인증을 사용하며 [Claude Code](https://code.claude.com/docs/en/cli-reference)는 `claude auth login`을 실행합니다. 화면에 나온 링크를 다른 기기에서 열어 계정 인증을 완료할 수 있습니다. 조직 정책이나 CLI 버전에 따라 브라우저 인증 및 코드 입력이 필요합니다. API 키를 입력받지 않습니다.

| 입력 | 동작 |
| --- | --- |
| 자연어 + Enter | 선택한 에이전트와 대화 |
| 한/영, 오른쪽 Alt, Shift+Space | 두벌식 한글과 영문 전환 |
| PgUp / PgDn | 출력 기록 스크롤 |
| 음량 키, Alt+↑/↓, Alt+W/S | 음량 조절과 비프음 |
| `!wifi` | Wi-Fi 다시 검색 |
| `!login-openai`, `!login-anthropic` | 계정 로그인 후 선택 |
| `!switch-openai`, `!switch-anthropic` | 이전에 로그인한 에이전트 선택 |
| `!edit -~/메모.txt` | UTF-8 문서 편집. 입력 후 0.7초가 지나면 자동 저장 |
| `!image -~/사진.png` | 터미널 높이의 1/3 이내로 표시 |
| `!image -fullscreen -~/사진.png` | 전체 화면. Esc로 복귀 |
| `!movie -~/영상.mp4` | mpv의 DRM 출력으로 전체 화면 재생 |
| `!pt -~/발표.pdf` | PDF, MD, DOCX, DOC 전체 화면. 방향키로 이동하고 Esc로 복귀 |
| `!run pwd` | 로컬 Bash 명령을 PTY에서 실행. Ctrl+C로 중단, Esc로 닫기 |
| `!reload`, `!help`, `!quit` | 설정 다시 읽기, 도움말, 종료 |

- 경로에 공백이 있으면 그대로 입력해도 됩니다. 편집기에서 Ctrl+O 또는 Ctrl+S는 저장, Ctrl+K는 줄 잘라내기, Ctrl+U는 붙여넣기입니다. Esc 또는 Ctrl+X로 저장하고 돌아갑니다. 외부 변경 등으로 저장에 실패하면 편집기가 열린 채로 유지되며 Ctrl+Q로 변경을 버릴 수 있습니다.
- 영상은 ←/→로 5초, ↑/↓로 60초 이동합니다. Space로 재생·정지, Backspace로 처음 이동, Enter로 우측 하단 경과 시간과 전체 길이 표시, Esc로 종료합니다. mpv에 DRM 장치를 넘기기 위해 화면을 다시 열므로 기존 인라인 이미지가 제거됩니다.
- MD는 Pandoc으로 ODT 변환 후, DOC와 DOCX는 직접 LibreOffice의 헤드리스 모드로 PDF로 변환합니다. MuPDF가 현재 페이지만 렌더링합니다. 설치된 폰트와 변환기에 따라 페이지 구성이 달라질 수 있습니다.

### agentlab 안에서 sudo 사용

채팅 입력창에서 `!run sudo -v && echo OK`를 실행해 해당 명령의 인증 여부를 확인할 수 있습니다. `[sudo] password for 사용자:`가 뜨면 하단의 PTY 표시와 사용자 이름을 확인한 뒤 해당 Debian 계정의 로그인 암호를 입력하고 Enter를 누르세요. 채팅 메시지나 명령줄에 암호를 적지 마세요.

터미널이 입력 표시를 끄면 `입력 숨김 [EN]`이 나타나고 영문 입력으로 시작합니다. 입력한 문자와 별표는 보이지 않습니다. Shift+Space로 한글을 선택하거나 Ctrl+U로 현재 줄을 지울 수 있습니다. 입력 표시가 복구되거나 명령이 끝나면 원래 입력 모드로 돌아갑니다.

각 `!run`은 새 PTY를 사용하므로 다른 명령에서 암호를 다시 요청할 수 있습니다. `명령 실패`가 나오면 출력과 종료 상태를 확인하세요. 여러 작업을 한 줄로 실행하면 마지막 종료 상태만 표시될 수 있습니다.

## 설정과 권한

[기본 설정](config.toml)은 `~/.config/agentlab/config.toml`에 복사됩니다. `theme`은 `dark` 또는 `light`, `font_size`는 12~64px, `volume_step`은 1부터 100입니다. `volume_up`과 `volume_down`에는 SDL 스캔 코드 이름을 소문자로 지정합니다. Fn을 펌웨어가 처리하면 프로그램에서 Fn 자체를 감지할 수 없습니다. Fn 조합이 볼륨 키 이벤트를 발생시키는 키보드에서는 그대로 동작합니다. 그 외에는 Alt 조합이나 키보드가 실제 전달하는 키를 사용하세요.

[에이전트 스킬](skills/agentlab/SKILL.md)을 CLI 요청에 포함합니다. 전체 응답이 한 줄의 내장 명령일 때만 처리합니다. Codex는 읽기 전용 모드에서 셸 도구를 끄고, Claude Code는 내장 도구를 끕니다. 앱이 에이전트의 `!run` 제안을 표시하면 명령 전체를 검토한 뒤 Ctrl+Y로 승인하거나 Esc로 거절합니다. GUI 설치와 agentlab 변경을 포함한 **모든 에이전트 셸 명령**에 이 절차를 적용합니다. 실행 결과 전송도 별도 승인합니다. 사용자가 직접 입력한 `!run`은 즉시 실행됩니다. sudo는 시스템 인증 정책을 따르며 설치기가 무암호 sudo를 설정하지 않습니다. PTY는 줄 단위 명령과 로그인 프롬프트용이며 전체 VT 화면 에뮬레이터가 아닙니다.

`~/.config/agentlab/history.sqlite3`에 대화와 선택한 에이전트를 저장합니다. 대화는 평문이며 각 제공자의 최근 기록만 해당 CLI에 전달합니다. 하단의 Codex와 Claude 사용량은 이 앱에서 받은 응답의 누적 토큰 수입니다. t, kt, Mt는 각각 1개, 천 개, 백만 개 단위입니다. 구독 잔여량이나 외부 세션 사용량은 집계하지 않습니다.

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
