//! 도움말 → 증상별 문제 해결: 증상을 누르면 확인할 순서가 나오고, 관련 창을 바로 연다.
//! 글이 길어 en.json 대신 여기에 두 말을 함께 둔다.

use crate::app::App;
use eframe::egui::{self, RichText};
use std::sync::atomic::{AtomicBool, Ordering};
use wp_core::i18n::{is_en, tr};

static OPEN: AtomicBool = AtomicBool::new(false);

pub fn open() {
    OPEN.store(true, Ordering::Relaxed);
}

struct Symptom {
    title: [&'static str; 2],
    /// 확인할 순서 (한 줄에 하나)
    steps: [&'static str; 2],
    /// 바로 열 창: (메뉴 id, 메뉴 이름 = 단추 글)
    go: &'static [(&'static str, &'static str)],
}

const LIST: &[Symptom] = &[
    Symptom {
        title: ["TV · 프로젝터에 안 나와요", "Nothing on the TV or projector"],
        steps: [
            "TV · 프로젝터의 전원과 입력(HDMI 번호)을 확인합니다.\nWindows 에서 Win+P 를 눌러 '확장'을 고릅니다. '복제'이면 조작 화면이 그대로 나갑니다.\n송출 → 예배당 화면 켜기·끄기(Ctrl+Shift+F)로 출력 창을 켭니다.\n다른 모니터에 뜨면 화면 → 출력 설정에서 모니터를 다시 고릅니다.\n창은 떴는데 검으면 순서를 송출했는지, '화면 비우기'나 '글자 숨김'이 켜져 있지 않은지 봅니다.",
            "Check the TV or projector power and input (HDMI number).\nOn Windows press Win+P and choose Extend. With Duplicate the control screen is shown.\nTurn the output window on with Go live → Turn sanctuary screen on/off (Ctrl+Shift+F).\nIf it opens on the wrong monitor, pick the monitor again under Screen → Output settings.\nIf the window is black, check that an item has been sent and that Clear screen or Hide text is not on.",
        ],
        go: &[("d:output", "출력 설정"), ("b:diagnose", "연결 점검")],
    },
    Symptom {
        title: ["OBS 에 자막이 안 나와요", "No captions in OBS"],
        steps: [
            "연결 → OBS 주소 복사에서 '투명 자막'(카메라 위에 자막) 또는 '예배당 화면 그대로' 주소를 복사합니다.\nOBS 에서 소스 + → 브라우저를 넣고 주소를 붙여 넣습니다. 너비 1920, 높이 1080.\n소스 목록에서 브라우저 소스를 카메라보다 위에 둡니다.\n순서를 송출해 보고, 안 나오면 브라우저 소스 속성의 '현재 페이지 새로고침'을 누릅니다.\nOBS 가 다른 컴퓨터에 있으면 연결 → 내부망 출력을 켜고 그 창의 주소를 씁니다.",
            "Copy an address from Connect → Copy OBS address: the transparent captions one (over the camera) or the full sanctuary screen one.\nIn OBS add Sources + → Browser and paste the address. Width 1920, height 1080.\nPlace the browser source above the camera in the source list.\nSend an item. If nothing appears, press 'Refresh cache of current page' in the source properties.\nIf OBS runs on another computer, turn on Connect → LAN output and use the address shown there.",
        ],
        go: &[("d:lan", "내부망 출력"), ("d:obs", "OBS 원격 조작")],
    },
    Symptom {
        title: ["휴대폰 리모컨이 안 열려요", "The phone remote does not open"],
        steps: [
            "연결 → 휴대폰 리모컨에서 리모컨을 켰는지 확인합니다.\n휴대폰과 이 컴퓨터가 같은 Wi-Fi 인지 확인합니다. 휴대폰의 모바일 데이터는 끕니다.\n그 창의 방화벽 줄에 '열기'가 있으면 누릅니다.\n손님용 Wi-Fi 는 기기끼리 연결을 막는 경우가 있습니다. 다른 Wi-Fi 로 해 봅니다.\n같은 Wi-Fi 를 쓸 수 없으면 그 창의 '다른 망에서도 쓰기 (인터넷 중계)'를 켭니다.",
            "Check that the remote is turned on under Connect → Phone remote.\nThe phone and this computer must be on the same Wi-Fi. Turn mobile data off.\nIf the firewall line in that window offers to open it, press it.\nGuest Wi-Fi often blocks devices from reaching each other. Try another network.\nIf the same Wi-Fi is not possible, turn on 'Use from other networks (internet relay)' in that window.",
        ],
        go: &[("d:remote", "휴대폰 리모컨")],
    },
    Symptom {
        title: ["영상 · 음악 소리가 안 나요", "No sound from video or music"],
        steps: [
            "소리는 예배당 화면 창에서만 납니다. 미리보기와 송출 뷰어에서는 나지 않습니다.\n송출 → 예배당 화면 켜기·끄기로 출력 창을 켭니다.\n화면 → 출력 설정의 '영상 · 유튜브 소리'에서 소리 낼 출력을 확인합니다.\n순서 편집에서 '소리'가 켜져 있는지 확인합니다.\nWindows 소리 설정의 출력 장치(HDMI, 음향 장비)와 볼륨 믹서를 확인합니다.",
            "Sound plays only from the sanctuary screen window, not from the preview or live viewers.\nTurn the output window on with Go live → Turn sanctuary screen on/off.\nCheck which output plays sound under Screen → Output settings → Video · YouTube sound.\nCheck that Sound is on in the item editor.\nCheck the output device (HDMI, sound system) and the volume mixer in Windows.",
        ],
        go: &[("d:output", "출력 설정")],
    },
    Symptom {
        title: ["유튜브 영상이 안 나와요", "A YouTube video does not play"],
        steps: [
            "인터넷 연결을 확인합니다.\n올린 사람이 퍼가기를 막은 영상, 비공개 · 연령 제한 영상은 재생되지 않습니다. 다른 영상을 쓰거나 파일로 받아 라이브러리에 넣습니다.\n방송(OBS)에도 내보내려면 순서 편집의 'OBS 화면에도 내보내기'를 켭니다.\n광고가 나올 수 있으니 예배 전에 한 번 틀어 봅니다.",
            "Check the internet connection.\nVideos with embedding disabled, private or age-restricted videos do not play. Use another video, or add a file to the library.\nTo show it on the broadcast (OBS) too, turn on 'Also send to the OBS output' in the item editor.\nAds may appear, so play it once before the service.",
        ],
        go: &[],
    },
    Symptom {
        title: ["방송에 목소리가 안 나가요", "No voice on the broadcast"],
        steps: [
            "연결 → OBS 원격 조작의 '마이크'에서 음소거가 켜져 있지 않은지 확인합니다.\nOBS 오디오 믹서의 막대가 움직이는지 봅니다. 움직이지 않으면 OBS 설정 → 오디오의 장치를 확인합니다.\n음향 장비에서 방송용으로 나가는 선과 볼륨을 확인합니다.",
            "Check under Connect → OBS remote control → Microphones that nothing is muted.\nWatch the meters in the OBS audio mixer. If they do not move, check the device under OBS Settings → Audio.\nCheck the cable and level from the sound desk to the broadcast computer.",
        ],
        go: &[("d:obs", "OBS 원격 조작")],
    },
    Symptom {
        title: ["설치 · 실행이 막혀요 (Windows · 맥)", "Windows or macOS blocks the app"],
        steps: [
            "Windows 의 'PC 보호' 창이 뜨면 '추가 정보' → '실행'을 누릅니다.\n맥에서 열 수 없다고 나오면 시스템 설정 → 개인정보 보호 및 보안에서 '그래도 열기'를 누릅니다.\n맥에서는 전역 단축키와 PowerPoint 기능을 쓸 수 없습니다.\n그래도 안 되면 도움말 → 로그 묶음 저장… 파일을 문제 알리기에 붙여 주세요.",
            "If Windows shows 'Windows protected your PC', press More info → Run anyway.\nIf macOS says the app cannot be opened, press Open Anyway under System Settings → Privacy & Security.\nGlobal shortcuts and PowerPoint features are not available on macOS.\nIf it still fails, attach the file from Help → Save log bundle to a problem report.",
        ],
        go: &[("b:logbundle", "로그 묶음 저장…"), ("a:help-issue", "문제 알리기 · 건의")],
    },
];

impl App {
    pub(crate) fn trouble_window(&mut self, ctx: &egui::Context) {
        let mut open = OPEN.load(Ordering::Relaxed);
        if !open {
            return;
        }
        let lang = usize::from(is_en());
        let mut go = None;
        crate::widgets_win::window(ctx, "trouble", tr("증상별 문제 해결"), [600.0, 560.0]).open(&mut open).show(ctx, |ui| {
            let p = crate::theme::pal();
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                for (n, s) in LIST.iter().enumerate() {
                    // 점검 실행(--open-help N)에서는 그 항목을 펼친 채로 찍는다
                    let first = std::env::args().skip_while(|a| a != "--open-help").nth(1).and_then(|a| a.parse::<usize>().ok()) == Some(n);
                    egui::CollapsingHeader::new(RichText::new(s.title[lang]).strong()).id_salt(("trouble", n)).default_open(first).show(ui, |ui| {
                        for (i, line) in s.steps[lang].lines().enumerate() {
                            ui.horizontal_top(|ui| {
                                ui.label(RichText::new(format!("{}.", i + 1)).color(p.muted));
                                ui.add(egui::Label::new(line).wrap());
                            });
                        }
                        if !s.go.is_empty() {
                            ui.add_space(4.0);
                            ui.horizontal_wrapped(|ui| {
                                for (id, label) in s.go {
                                    if ui.add(crate::widgets_win::secondary(tr(label))).clicked() {
                                        go = Some(*id);
                                    }
                                }
                            });
                        }
                        ui.add_space(6.0);
                    });
                }
            });
        });
        OPEN.store(open, Ordering::Relaxed);
        if let Some(id) = go {
            crate::track_c::handle_menu(self, id);
        }
    }
}
