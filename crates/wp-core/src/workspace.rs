//! 자유 패널 배치(도킹) 작업공간 모델 v4 (v1·v2·v3 옛 배치 자동 이어받기 · 송출 필수 보호).
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Pane {
    Cue,
    /// 성경 책 (v4 부터 독립 패널로 분리 가능, 기본은 큐시트 판 묶음)
    Books,
    #[serde(alias = "Bible")]
    Main,
    Quick,
    Library,
    Stage,
    Media,
    /// 소스 목록 (v4, 인스펙터 탭)
    Sources,
    /// AI 채팅으로 슬라이드 고치기 (v4, 인스펙터 탭)
    Ai,
    Preview,
    Live,
    /// 바구니 (v3 부터)
    Basket,
    /// 예배 시간표 (v4, 아래 서랍 탭)
    Timeline,
    /// 화면 구성 단추 줄 (독립 패널로 떼어냈을 때만 트리에 들어감 — 기본은 보기 아래 동반)
    SceneBar,
}

impl Pane {
    /// 기본 배치에 모두 들어가는 표준 패널 13개 (SceneBar 는 선택 분리 패널이라 제외)
    pub const ALL: [Self; 13] = [
        Self::Cue,
        Self::Books,
        Self::Main,
        Self::Quick,
        Self::Library,
        Self::Stage,
        Self::Media,
        Self::Sources,
        Self::Ai,
        Self::Preview,
        Self::Live,
        Self::Basket,
        Self::Timeline,
    ];
    /// 선택 분리 패널(SceneBar)까지 포함한 전체 14개
    pub const ALL_WITH_OPTIONAL: [Self; 14] = [
        Self::Cue,
        Self::Books,
        Self::Main,
        Self::Quick,
        Self::Library,
        Self::Stage,
        Self::Media,
        Self::Sources,
        Self::Ai,
        Self::Preview,
        Self::Live,
        Self::Basket,
        Self::Timeline,
        Self::SceneBar,
    ];
    pub fn is_live(self) -> bool {
        self == Self::Live
    }
    pub fn is_optional(self) -> bool {
        self == Self::SceneBar
    }
    /// 송출 필수 보호 대상인가 (LIVE 는 늘 보호, 미리보기는 미리보기 모드일 때 보호)
    pub fn is_protected(self, preview_mode: bool) -> bool {
        self == Self::Live || (preview_mode && self == Self::Preview)
    }
    /// 전체 이름 (창 제목 · 관리 목록)
    pub fn title(self) -> &'static str {
        match self {
            Self::Cue => "큐시트",
            Self::Books => "성경 책",
            Self::Main => "본문 · 편집",
            Self::Quick => "글자",
            Self::Library => "라이브러리",
            Self::Stage => "무대",
            Self::Media => "미디어",
            Self::Sources => "소스",
            Self::Ai => "AI",
            Self::Preview => "다음",
            Self::Live => "송출 중",
            Self::Basket => "바구니",
            Self::Timeline => "예배 시간표",
            Self::SceneBar => "화면 구성",
        }
    }
    /// 탭 줄에 쓰는 짧은 이름
    pub fn tab_title(self) -> &'static str {
        match self {
            Self::Cue => "순서",
            Self::Books => "성경 책",
            Self::Main => "본문 · 편집",
            Self::Quick => "글자",
            Self::Library => "라이브러리",
            Self::Stage => "무대",
            Self::Media => "미디어",
            Self::Sources => "소스",
            Self::Ai => "AI",
            Self::Preview => "다음",
            Self::Live => "송출 중",
            Self::Basket => "바구니",
            Self::Timeline => "예배 시간표",
            Self::SceneBar => "화면 구성",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Node {
    Pane(Pane),
    Tabs {
        panes: Vec<Pane>,
        active: Pane,
        #[serde(default)]
        collapsed: bool,
    },
    Split {
        horizontal: bool,
        ratio: f32,
        a: Box<Node>,
        b: Box<Node>,
    },
}

impl Node {
    pub fn split(horizontal: bool, ratio: f32, a: Self, b: Self) -> Self {
        Self::Split {
            horizontal,
            ratio,
            a: Box::new(a),
            b: Box::new(b),
        }
    }
    pub fn tabs(panes: Vec<Pane>) -> Self {
        Self::Tabs {
            active: panes[0],
            panes,
            collapsed: false,
        }
    }
    pub fn tabs_active(panes: Vec<Pane>, active: Pane) -> Self {
        let active = if panes.contains(&active) { active } else { panes[0] };
        Self::Tabs {
            panes,
            active,
            collapsed: false,
        }
    }
    pub fn contains(&self, p: Pane) -> bool {
        match self {
            Self::Pane(x) => *x == p,
            Self::Tabs { panes, .. } => panes.contains(&p),
            Self::Split { a, b, .. } => a.contains(p) || b.contains(p),
        }
    }
    pub fn count(&self) -> usize {
        match self {
            Self::Pane(_) => 1,
            Self::Tabs { panes, .. } => panes.len(),
            Self::Split { a, b, .. } => a.count() + b.count(),
        }
    }
    pub fn remove(self, p: Pane) -> Option<Self> {
        match self {
            Self::Pane(x) => {
                if x == p {
                    None
                } else {
                    Some(Self::Pane(x))
                }
            }
            Self::Tabs {
                mut panes,
                mut active,
                collapsed,
            } => {
                panes.retain(|x| *x != p);
                if panes.is_empty() {
                    None
                } else {
                    if active == p {
                        active = panes[0]
                    }
                    Some(Self::Tabs {
                        panes,
                        active,
                        collapsed,
                    })
                }
            }
            Self::Split {
                horizontal,
                ratio,
                a,
                b,
            } => match (a.remove(p), b.remove(p)) {
                (Some(a), Some(b)) => Some(Self::split(horizontal, ratio, a, b)),
                (a, b) => a.or(b),
            },
        }
    }
    /// side: 0 왼쪽 · 1 오른쪽 · 2 위 · 3 아래 · 4 가운데 탭 합치기
    /// LIVE 가 다른 탭 뒤에 가려지지 않게: LIVE 가 끼어 있는 가운데 합치기(side == 4)는 분할로 바꾼다.
    pub fn insert(&mut self, p: Pane, target: Pane, side: u8) {
        match self {
            Self::Split { a, b, .. } => {
                if a.contains(target) {
                    a.insert(p, target, side)
                } else {
                    b.insert(p, target, side)
                }
            }
            _ if self.contains(target) => {
                // Q3(추천안 A): LIVE 는 다른 패널과 탭으로 합쳐 가려지지 않는다
                let side = if side == 4 && (p == Pane::Live || self.contains(Pane::Live)) {
                    if p == Pane::Preview { 0 } else { 2 }
                } else {
                    side
                };
                if side == 4 {
                    match self {
                        Self::Tabs { panes, active, collapsed } => {
                            if !panes.contains(&p) {
                                panes.push(p);
                            }
                            *active = p;
                            *collapsed = false;
                        }
                        Self::Pane(t) => *self = Self::tabs_active(vec![*t, p], p),
                        _ => {}
                    }
                } else {
                    let old = self.clone();
                    *self = if side == 0 || side == 2 {
                        Self::split(side < 2, 0.5, Self::Pane(p), old)
                    } else {
                        Self::split(side < 2, 0.5, old, Self::Pane(p))
                    }
                }
            }
            _ => {}
        }
    }
    /// 대상 탭 묶음에 p 를 비활성 탭으로 조용히 끼운다 (마이그레이션용)
    fn append_tab_quiet(&mut self, p: Pane, target: Pane) -> bool {
        match self {
            Self::Split { a, b, .. } => a.append_tab_quiet(p, target) || b.append_tab_quiet(p, target),
            Self::Tabs { panes, .. } if panes.contains(&target) => {
                if !panes.contains(&p) {
                    panes.push(p);
                }
                true
            }
            Self::Pane(t) if *t == target => {
                *self = Self::tabs(vec![*t, p]);
                true
            }
            _ => false,
        }
    }
    pub fn group(&self, p: Pane) -> Option<Node> {
        match self {
            Self::Split { a, b, .. } => a.group(p).or_else(|| b.group(p)),
            n if n.contains(p) => Some(n.clone()),
            _ => None,
        }
    }
    pub fn rendered(&self, p: Pane) -> bool {
        match self {
            Self::Pane(x) => *x == p,
            Self::Tabs { active, collapsed, .. } => *active == p && !collapsed,
            Self::Split { a, b, .. } => a.rendered(p) || b.rendered(p),
        }
    }
    pub fn folded(&self) -> bool {
        matches!(self, Self::Tabs { collapsed: true, .. })
    }
    /// p 가 들어 있는 탭 묶음을 펼치고 활성 탭으로 만든다
    pub fn reveal(&mut self, p: Pane) -> bool {
        match self {
            Self::Pane(x) => *x == p,
            Self::Tabs { panes, active, collapsed } if panes.contains(&p) => {
                *active = p;
                *collapsed = false;
                true
            }
            Self::Split { a, b, .. } => a.reveal(p) || b.reveal(p),
            _ => false,
        }
    }
    pub fn set_collapsed(&mut self, p: Pane, want: bool) -> bool {
        match self {
            Self::Pane(x) if *x == p => {
                if want && *x != Pane::Live {
                    *self = Self::Tabs {
                        panes: vec![*x],
                        active: *x,
                        collapsed: true,
                    };
                }
                true
            }
            Self::Tabs { panes, collapsed, .. } if panes.contains(&p) => {
                if !want || !panes.contains(&Pane::Live) {
                    *collapsed = want;
                }
                true
            }
            Self::Split { a, b, .. } => a.set_collapsed(p, want) || b.set_collapsed(p, want),
            _ => false,
        }
    }
    pub fn is_collapsed(&self, p: Pane) -> bool {
        match self {
            Self::Tabs { panes, collapsed, .. } if panes.contains(&p) => *collapsed,
            Self::Split { a, b, .. } => a.is_collapsed(p) || b.is_collapsed(p),
            _ => false,
        }
    }
    /// 접힌 경계는 저장 비율을 바꾸지 않는다. 펼치면 접기 전 비율을 쓴다.
    pub fn resize_ratio(ratio: &mut f32, a: &Node, b: &Node, value: f32) {
        if !a.folded() && !b.folded() && value.is_finite() {
            *ratio = value.clamp(0.08, 0.92);
        }
    }
    /// LIVE 가 다른 탭과 한 묶음에 들어가 있거나 접혀 있으면 꺼내어 항상 보이게 만든다
    fn unbury_live(&mut self) {
        match self {
            Self::Pane(_) => {}
            Self::Tabs { panes, active, collapsed } if panes.contains(&Pane::Live) => {
                *collapsed = false;
                if panes.len() > 1 {
                    let others: Vec<Pane> = panes.iter().copied().filter(|x| *x != Pane::Live).collect();
                    let next_active = if *active == Pane::Live { others[0] } else { *active };
                    let other_node = if others.len() == 1 {
                        Self::Pane(others[0])
                    } else {
                        Self::tabs_active(others, next_active)
                    };
                    *self = Self::split(true, 0.5, other_node, Self::Pane(Pane::Live));
                } else {
                    *active = Pane::Live;
                }
            }
            Self::Tabs { .. } => {}
            Self::Split { a, b, .. } => {
                a.unbury_live();
                b.unbury_live();
            }
        }
    }
    fn valid(&self, seen: &mut Vec<Pane>, depth: usize) -> bool {
        if depth > 16 {
            return false;
        }
        match self {
            Self::Pane(p) => {
                if seen.contains(p) {
                    false
                } else {
                    seen.push(*p);
                    true
                }
            }
            Self::Tabs { panes, active, .. } => {
                !panes.is_empty()
                    && panes.contains(active)
                    && panes.iter().all(|p| Self::Pane(*p).valid(seen, depth + 1))
            }
            Self::Split { ratio, a, b, .. } => {
                ratio.is_finite()
                    && (0.08..=0.92).contains(ratio)
                    && a.valid(seen, depth + 1)
                    && b.valid(seen, depth + 1)
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Floating {
    pub pane: Pane,
    #[serde(default)]
    pub group: Option<Node>,
    #[serde(default)]
    pub position: Option<[f32; 2]>,
    #[serde(default)]
    pub size: Option<[f32; 2]>,
    /// true 면 둘째 모니터로 옮길 수 있는 별도 OS 창, false 면 프로그램 안 떠 있는 창
    #[serde(default)]
    pub os_window: bool,
}

impl Floating {
    pub fn node(&self) -> Node {
        self.group.clone().unwrap_or(Node::Pane(self.pane))
    }
    fn contains(&self, p: Pane) -> bool {
        self.node().contains(p)
    }
    fn valid(&self, seen: &mut Vec<Pane>) -> bool {
        let node = self.node();
        !matches!(node, Node::Split { .. })
            && node.contains(self.pane)
            && node.valid(seen, 0)
            && self.position.is_none_or(|v| v.iter().all(|x| x.is_finite()))
            && self
                .size
                .is_none_or(|v| v.iter().all(|x| x.is_finite() && *x >= 100.0 && *x <= 20000.0))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    pub id: String,
    pub name: String,
    pub layout: Option<Node>,
    #[serde(default)]
    pub floating: Vec<Floating>,
}

/// 지금 배치 판. 2 → 3: 바구니 · 3 → 4: 전문가 맥 도킹(성경 책 · 소스 · AI · 시간표 · 예시 3종 · OS 창)
pub const VERSION: u8 = 4;

/// 위 : 바구니(아래 서랍) 높이 비율
const BASKET_RATIO: f32 = 0.78;

/// 옛 배치(v1·v2)에 바구니가 없으면 맨 아래 가로 띠로 넣는다
fn add_basket(layout: &mut Option<Node>, floating: &[Floating]) {
    if layout.as_ref().is_some_and(|n| n.contains(Pane::Basket))
        || floating.iter().any(|f| f.contains(Pane::Basket))
    {
        return;
    }
    if let Some(n) = layout.take() {
        *layout = Some(Node::split(false, 0.8, n, Node::Pane(Pane::Basket)));
    }
}

/// v3 이하 배치에 새로 생긴 v4 패널(성경 책 · 소스 · AI · 예배 시간표)을 자연스러운 짝 탭에 채운다
fn migrate_v4_panes(layout: &mut Option<Node>, floating: &[Floating]) {
    let has = |layout: &Option<Node>, p: Pane| {
        layout.as_ref().is_some_and(|n| n.contains(p)) || floating.iter().any(|f| f.contains(p))
    };
    let pairs = [
        (Pane::Books, &[Pane::Cue, Pane::Library][..]),
        (Pane::Sources, &[Pane::Quick, Pane::Stage, Pane::Media][..]),
        (Pane::Ai, &[Pane::Quick, Pane::Sources, Pane::Main][..]),
        (Pane::Timeline, &[Pane::Basket, Pane::Stage][..]),
    ];
    for (p, targets) in pairs {
        if has(layout, p) {
            continue;
        }
        let mut placed = false;
        if let Some(n) = layout.as_mut() {
            for &t in targets {
                if n.append_tab_quiet(p, t) {
                    placed = true;
                    break;
                }
            }
        }
        if !placed {
            if let Some(n) = layout.take() {
                *layout = Some(Node::split(true, 0.8, n, Node::Pane(p)));
            } else {
                *layout = Some(Node::Pane(p));
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Workspace {
    pub version: u8,
    pub active: String,
    pub locked: bool,
    /// 예배당 화면을 켜면 자동으로 배치 잠그기 (Q4 추천안 B, 기본 꺼짐)
    #[serde(default)]
    pub auto_lock_on_output: bool,
    pub layout: Option<Node>,
    pub saved: Vec<Saved>,
    #[serde(default)]
    pub floating: Vec<Floating>,
}

impl Default for Workspace {
    fn default() -> Self {
        Self {
            version: VERSION,
            active: "b-default".into(),
            locked: false,
            auto_lock_on_output: false,
            layout: Self::builtin("b-default"),
            saved: vec![],
            floating: vec![],
        }
    }
}

impl Workspace {
    /// 기본 제공 배치 3종 (Ctrl+Alt+1~3)
    pub const BUILTINS: [(&'static str, &'static str); 3] = [
        ("b-default", "기본"),
        ("b-worship", "찬양 위주"),
        ("b-sermon", "설교 · 성경 위주"),
    ];

    /// 예전 v2/v3 기본 배치 모양 (업그레이드 시 '수정 안 한 옛 기본' 인지 판별)
    fn legacy_default_v3() -> Option<Node> {
        use Pane::*;
        let main = Node::split(
            true,
            0.2,
            Node::Pane(Cue),
            Node::split(
                true,
                0.55,
                Node::split(
                    false,
                    0.6,
                    Node::Pane(Main),
                    Node::tabs(vec![Quick, Library, Stage, Media]),
                ),
                Node::split(false, 0.5, Node::Pane(Preview), Node::Pane(Live)),
            ),
        );
        Some(Node::split(false, 0.8, main, Node::Pane(Basket)))
    }

    /// v4 기본 제공 배치 (옛 id b-prep · b-live · b-simple 도 호환 유지)
    pub fn builtin(id: &str) -> Option<Node> {
        use Pane::*;
        match id {
            "b-worship" | "b-live" => {
                // 찬양 위주: 왼쪽(큐시트 / 바구니) · 가운데(보기[다음|송출 중 크게] / 본문·편집) · 오른쪽(라이브러리 / AI·글자…) · 아래(시간표 접힘)
                let left = Node::split(false, 0.58, Node::Pane(Cue), Node::Pane(Basket));
                let viewers = Node::split(true, 0.36, Node::Pane(Preview), Node::Pane(Live));
                let center = Node::split(false, 0.48, viewers, Node::Pane(Main));
                let right = Node::split(
                    false,
                    0.46,
                    Node::tabs(vec![Library, Media]),
                    Node::tabs(vec![Ai, Quick, Stage, Sources, Books]),
                );
                let top = Node::split(true, 0.20, left, Node::split(true, 0.74, center, right));
                let bottom = Node::Tabs {
                    panes: vec![Timeline],
                    active: Timeline,
                    collapsed: true,
                };
                Some(Node::split(false, 0.82, top, bottom))
            }
            "b-sermon" | "b-prep" => {
                // 설교 · 성경 위주: 왼쪽(큐시트 / 성경 책) · 가운데(보기 / 본문 넓게) · 오른쪽(무대 타이머 / 글자·AI…) · 아래(예배 시간표 활성)
                let left = Node::split(false, 0.46, Node::Pane(Cue), Node::Pane(Books));
                let viewers = Node::split(true, 0.5, Node::Pane(Preview), Node::Pane(Live));
                let center = Node::split(false, 0.40, viewers, Node::Pane(Main));
                let right = Node::split(
                    false,
                    0.42,
                    Node::Pane(Stage),
                    Node::tabs(vec![Quick, Ai, Sources, Library, Media]),
                );
                let top = Node::split(true, 0.21, left, Node::split(true, 0.75, center, right));
                let bottom = Node::tabs_active(vec![Timeline, Basket], Timeline);
                Some(Node::split(false, 0.82, top, bottom))
            }
            "b-simple" => {
                // 옛 '간단' 호환: 큐시트 | (송출 중 / 본문) + 나머지 표준 패널은 아래 서랍에
                let main = Node::split(
                    true,
                    0.26,
                    Node::tabs(vec![Cue, Books, Library]),
                    Node::split(
                        false,
                        0.5,
                        Node::split(true, 0.4, Node::Pane(Preview), Node::Pane(Live)),
                        Node::Pane(Main),
                    ),
                );
                let bottom = Node::Tabs {
                    panes: vec![Basket, Timeline, Quick, Stage, Media, Sources, Ai],
                    active: Basket,
                    collapsed: true,
                };
                Some(Node::split(false, 0.82, main, bottom))
            }
            _ => {
                // 기본 배치 (a481017 설치판과 동일한 뼈대)
                let left = Node::tabs(vec![Cue, Books, Library]);
                let viewers = Node::split(true, 0.5, Node::Pane(Preview), Node::Pane(Live));
                let center = Node::split(false, 0.56, viewers, Node::Pane(Main));
                let right = Node::tabs(vec![Quick, Stage, Media, Sources, Ai]);
                let top = Node::split(true, 0.21, left, Node::split(true, 0.75, center, right));
                let bottom = Node::tabs_active(vec![Basket, Timeline], Basket);
                Some(Node::split(false, BASKET_RATIO, top, bottom))
            }
        }
    }

    fn is_builtin(id: &str) -> bool {
        Self::BUILTINS.iter().any(|(x, _)| *x == id)
            || matches!(id, "b-prep" | "b-live" | "b-simple")
    }

    pub fn valid_layout(n: &Option<Node>, floating: &[Floating]) -> bool {
        let mut seen = vec![];
        n.as_ref().is_some_and(|n| n.valid(&mut seen, 0))
            && floating.iter().all(|f| f.valid(&mut seen))
    }

    /// 송출 필수 보호: LIVE 가 없거나 다른 탭 뒤에 가려져 있으면 즉시 꺼내 보이게 한다
    pub fn ensure_live_safe(&mut self) {
        if let Some(n) = &mut self.layout {
            n.unbury_live();
        }
        // 떠 있는 묶음 안에 LIVE 가 다른 탭과 섞여 있으면 LIVE 만 분리해 메인에 복귀
        let mut extracted_live = false;
        for f in &mut self.floating {
            if f.contains(Pane::Live) {
                let node = f.node();
                if let Node::Tabs { panes, active, .. } = node {
                    if panes.len() > 1 {
                        let others: Vec<Pane> = panes.into_iter().filter(|x| *x != Pane::Live).collect();
                        let next_active = if active == Pane::Live { others[0] } else { active };
                        f.pane = next_active;
                        f.group = Some(if others.len() == 1 {
                            Node::Pane(others[0])
                        } else {
                            Node::tabs_active(others, next_active)
                        });
                        extracted_live = true;
                    } else {
                        f.group = Some(Node::Pane(Pane::Live));
                    }
                }
            }
        }
        if extracted_live || !self.visible(Pane::Live) {
            self.layout = Some(match self.layout.take() {
                Some(n) => Node::split(true, 0.65, n, Node::Pane(Pane::Live)),
                None => Node::Pane(Pane::Live),
            });
        }
    }

    pub fn load(settings: &Value) -> Self {
        let mut w = serde_json::from_value::<Self>(settings["rsWorkspace"].clone())
            .ok()
            .filter(|w| {
                (1..=VERSION).contains(&w.version)
                    && w.saved.len() <= 30
                    && Self::valid_layout(&w.layout, &w.floating)
                    && w.saved.iter().all(|s| {
                        !s.id.starts_with("b-")
                            && !s.id.is_empty()
                            && !s.name.trim().is_empty()
                            && Self::valid_layout(&s.layout, &s.floating)
                    })
            })
            .unwrap_or_default();
        if w.version < 3 {
            add_basket(&mut w.layout, &w.floating);
            for s in &mut w.saved {
                add_basket(&mut s.layout, &s.floating);
            }
        }
        if w.version < VERSION {
            // 수정하지 않은 옛 기본 배치는 새 전문가 맥 기본 배치로 자연스럽게 업그레이드
            if w.active == "b-default" && w.floating.is_empty() && w.layout == Self::legacy_default_v3() {
                w.layout = Self::builtin("b-default");
            } else {
                migrate_v4_panes(&mut w.layout, &w.floating);
            }
            for s in &mut w.saved {
                migrate_v4_panes(&mut s.layout, &s.floating);
                if let Some(n) = &mut s.layout {
                    n.unbury_live();
                }
            }
        }
        w.version = VERSION;
        if !Self::is_builtin(&w.active) && !w.saved.iter().any(|s| s.id == w.active) {
            w.active = "b-default".into()
        }
        if settings["rsWorkspace"].is_null() {
            w.locked = settings["dockLocked"].as_bool().unwrap_or(false)
        }
        w.ensure_live_safe();
        w
    }

    /// 현재 배치의 표시 이름
    pub fn active_name(&self) -> String {
        if let Some((_, name)) = Self::BUILTINS.iter().find(|(id, _)| *id == self.active) {
            return (*name).to_string();
        }
        if let Some(s) = self.saved.iter().find(|s| s.id == self.active) {
            return s.name.clone();
        }
        match self.active.as_str() {
            "b-prep" => "설교 · 성경 위주".into(),
            "b-live" => "찬양 위주".into(),
            "b-simple" => "간단".into(),
            _ => "기본".into(),
        }
    }

    /// side: 0 왼쪽 · 1 오른쪽 · 2 위 · 3 아래 · 4 가운데 탭 합치기
    pub fn move_to(&mut self, p: Pane, target: Pane, side: u8) {
        if self.locked
            || p == target
            || side > 4
            || !self.layout.as_ref().is_some_and(|n| n.contains(target))
        {
            return;
        }
        self.remove_floating(p);
        self.layout = self.layout.take().and_then(|n| n.remove(p));
        if let Some(n) = &mut self.layout {
            n.insert(p, target, side)
        }
        self.ensure_live_safe();
    }

    pub fn visible(&self, p: Pane) -> bool {
        self.layout.as_ref().is_some_and(|n| n.contains(p))
            || self.floating.iter().any(|f| f.contains(p))
    }

    /// 패널 보이기/숨기기 (LIVE 는 어떤 경우에도 숨길 수 없음)
    pub fn toggle(&mut self, p: Pane) {
        self.toggle_with_preview(p, false);
    }

    /// 송출 보호 규칙 포함 보이기/숨기기: LIVE 는 항상 금지, 미리보기 모드에선 Preview 도 숨기기 금지
    pub fn toggle_with_preview(&mut self, p: Pane, preview_mode: bool) {
        if self.locked {
            return;
        }
        if self.visible(p) {
            if p.is_protected(preview_mode) {
                return;
            }
            if self
                .layout
                .as_ref()
                .is_some_and(|n| n.contains(p) && n.count() == 1)
            {
                return;
            }
            self.layout = self.layout.take().and_then(|n| n.remove(p));
            self.remove_floating(p);
            self.ensure_live_safe();
        } else {
            self.attach(p)
        }
    }

    pub fn attach(&mut self, p: Pane) {
        if self.locked {
            return;
        }
        self.remove_floating(p);
        if self.layout.as_ref().is_some_and(|n| n.contains(p)) {
            return;
        }
        self.layout = Some(match self.layout.take() {
            Some(n) => Node::split(true, 0.65, n, Node::Pane(p)),
            None => Node::Pane(p),
        });
        self.ensure_live_safe();
    }

    pub fn float(&mut self, p: Pane) {
        self.float_mode(p, false);
    }

    /// 별도 OS 창(둘째 모니터)으로 바로 떼어 띄우기
    pub fn float_os(&mut self, p: Pane) {
        self.float_mode(p, true);
    }

    fn float_mode(&mut self, p: Pane, os_window: bool) {
        if self.locked
            || !self
                .layout
                .as_ref()
                .is_some_and(|n| n.contains(p) && n.count() > 1)
        {
            return;
        }
        self.layout = self.layout.take().and_then(|n| n.remove(p));
        self.floating.push(Floating {
            pane: p,
            group: None,
            position: None,
            size: None,
            os_window,
        });
    }

    pub fn set_floating_os(&mut self, p: Pane, os_window: bool) {
        if self.locked {
            return;
        }
        if let Some(f) = self.floating.iter_mut().find(|f| f.contains(p)) {
            f.os_window = os_window;
            f.position = None;
        }
    }

    fn remove_floating(&mut self, p: Pane) {
        self.floating = self
            .floating
            .drain(..)
            .filter_map(|mut f| {
                if !f.contains(p) {
                    return Some(f);
                }
                let node = f.node().remove(p)?;
                f.pane = match &node {
                    Node::Pane(p) => *p,
                    Node::Tabs { panes, .. } => panes[0],
                    _ => unreachable!(),
                };
                f.group = Some(node);
                Some(f)
            })
            .collect();
    }

    pub fn group(&self, p: Pane) -> Option<Node> {
        self.layout
            .as_ref()
            .and_then(|n| n.group(p))
            .or_else(|| self.floating.iter().find(|f| f.contains(p)).map(Floating::node))
    }

    pub fn float_group(&mut self, p: Pane) {
        self.float_group_mode(p, false);
    }

    pub fn float_group_os(&mut self, p: Pane) {
        self.float_group_mode(p, true);
    }

    fn float_group_mode(&mut self, p: Pane, os_window: bool) {
        if self.locked {
            return;
        }
        let Some(group) = self.layout.as_ref().and_then(|n| n.group(p)) else {
            return;
        };
        if self.layout.as_ref().unwrap().count() <= group.count() {
            return;
        }
        for tab in Pane::ALL_WITH_OPTIONAL.into_iter().filter(|t| group.contains(*t)) {
            self.layout = self.layout.take().and_then(|n| n.remove(tab));
        }
        let group = match group {
            Node::Tabs { panes, active, .. } => Node::Tabs {
                panes,
                active,
                collapsed: false,
            },
            n => n,
        };
        self.floating.push(Floating {
            pane: p,
            group: Some(group),
            position: None,
            size: None,
            os_window,
        });
    }

    pub fn attach_group(&mut self, p: Pane) {
        self.attach_group_inner(p, false);
    }

    /// 떠 있는 창을 닫을 때: 잠금 여부와 관계없이 패널이 사라지지 않게 메인으로 복귀
    pub fn attach_group_force(&mut self, p: Pane) {
        self.attach_group_inner(p, true);
    }

    fn attach_group_inner(&mut self, p: Pane, force: bool) {
        if self.locked && !force {
            return;
        }
        let Some(i) = self.floating.iter().position(|f| f.contains(p)) else {
            return;
        };
        let node = self.floating.remove(i).node();
        self.layout = Some(match self.layout.take() {
            Some(n) => Node::split(true, 0.65, n, node),
            None => node,
        });
        self.ensure_live_safe();
    }

    pub fn merge_group(&mut self, p: Pane, target: Pane) {
        if self.locked || !self.visible(target) {
            return;
        }
        let Some(group) = self.group(p) else {
            return;
        };
        if group.contains(target) {
            return;
        }
        // Q3: LIVE 는 다른 탭 묶음에 합쳐 가려지지 않는다
        if group.contains(Pane::Live) || self.group(target).is_some_and(|g| g.contains(Pane::Live)) {
            return;
        }
        let active = match &group {
            Node::Tabs { active, .. } => *active,
            _ => p,
        };
        let panes: Vec<_> = match group {
            Node::Tabs { panes, .. } => panes,
            _ => vec![p],
        };
        for tab in &panes {
            self.layout = self.layout.take().and_then(|n| n.remove(*tab));
            self.remove_floating(*tab);
        }
        for tab in panes.into_iter().filter(|t| *t != active).chain(std::iter::once(active)) {
            if let Some(n) = &mut self.layout {
                n.insert(tab, target, 4);
            }
            for f in &mut self.floating {
                if f.contains(target) {
                    let mut n = f.node();
                    n.insert(tab, target, 4);
                    f.group = Some(n);
                }
            }
        }
    }

    pub fn reveal(&mut self, p: Pane) {
        if !self.visible(p) {
            let was_locked = self.locked;
            self.locked = false;
            self.attach(p);
            self.locked = was_locked;
        }
        if let Some(n) = &mut self.layout {
            n.reveal(p);
        }
        for f in &mut self.floating {
            let mut n = f.node();
            if n.reveal(p) {
                f.group = Some(n);
            }
        }
    }

    pub fn is_collapsed(&self, p: Pane) -> bool {
        self.layout.as_ref().is_some_and(|n| n.is_collapsed(p))
    }

    pub fn set_collapsed(&mut self, p: Pane, want: bool) {
        if let Some(n) = &mut self.layout {
            n.set_collapsed(p, want);
        }
    }

    pub fn quick_rendered(&self) -> bool {
        self.layout.as_ref().is_some_and(|n| n.rendered(Pane::Quick))
            || self.floating.iter().any(|f| f.node().rendered(Pane::Quick))
    }

    pub fn save_as(&mut self, name: &str) {
        if name.trim().is_empty() || self.saved.len() >= 30 {
            return;
        }
        let mut id = format!("w{}", crate::util::now_ms());
        while self.saved.iter().any(|s| s.id == id) {
            id.push('x')
        }
        self.saved.push(Saved {
            id: id.clone(),
            name: name.trim().chars().take(40).collect(),
            layout: self.layout.clone(),
            floating: self.floating.clone(),
        });
        self.active = id
    }

    pub fn select(&mut self, id: &str) {
        if Self::is_builtin(id) {
            self.layout = Self::builtin(id);
            self.floating.clear();
            self.active = id.into();
            self.ensure_live_safe();
        } else if let Some(s) = self.saved.iter().find(|s| s.id == id).cloned() {
            self.layout = s.layout;
            self.floating = s.floating;
            self.active = id.into();
            self.ensure_live_safe();
        }
    }

    /// 기본 배치로 되돌리기 (긴급 복구: 잠금 중에도 동작, 저장된 배치 목록은 그대로 유지)
    pub fn reset_default(&mut self) {
        self.layout = Self::builtin("b-default");
        self.floating.clear();
        self.active = "b-default".into();
        self.ensure_live_safe();
    }

    /// 단축키 Ctrl+Alt+1~9: 기본 3종(0..3) + 사용자 저장본(3..)
    pub fn select_slot(&mut self, slot: usize) -> Option<String> {
        if slot < Self::BUILTINS.len() {
            let (id, name) = Self::BUILTINS[slot];
            self.select(id);
            return Some(name.to_string());
        }
        let idx = slot - Self::BUILTINS.len();
        let (id, name) = self.saved.get(idx).map(|s| (s.id.clone(), s.name.clone()))?;
        self.select(&id);
        Some(name)
    }

    pub fn delete(&mut self, id: &str) {
        self.saved.retain(|s| s.id != id);
        if self.active == id {
            self.select("b-default")
        }
    }

    pub fn rename_saved(&mut self, id: &str, name: &str) {
        let trimmed: String = name.trim().chars().take(40).collect();
        if trimmed.is_empty() {
            return;
        }
        if let Some(s) = self.saved.iter_mut().find(|s| s.id == id) {
            s.name = trimmed;
        }
    }

    pub fn move_up(&mut self, id: &str) {
        if let Some(i) = self.saved.iter().position(|s| s.id == id) {
            if i > 0 {
                self.saved.swap(i, i - 1)
            }
        }
    }

    pub fn move_down(&mut self, id: &str) {
        if let Some(i) = self.saved.iter().position(|s| s.id == id) {
            if i + 1 < self.saved.len() {
                self.saved.swap(i, i + 1)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_roundtrip_and_original() {
        let mut w = Workspace::default();
        w.move_to(Pane::Cue, Pane::Main, 4);
        w.float(Pane::Quick);
        w.save_as("예배");
        let mut s = serde_json::json!({"dockLayout":{"old":1},"workspaces":[1],"rsWorkspace":w});
        let before = s.clone();
        assert_eq!(Workspace::load(&s), w);
        s["rsWorkspace"] = serde_json::to_value(&w).unwrap();
        assert_eq!(s["dockLayout"], before["dockLayout"]);
        assert_eq!(s["workspaces"], before["workspaces"]);
    }

    #[test]
    fn workspace_migrate_v1() {
        let s = serde_json::json!({"rsWorkspace":{"version":1,"active":"b-default","locked":false,"layout":{"Pane":"Bible"},"saved":[]}});
        let w = Workspace::load(&s);
        assert_eq!(w.version, VERSION);
        assert!(w.visible(Pane::Main));
        assert!(w.visible(Pane::Basket));
        assert!(w.visible(Pane::Live), "송출 중은 어떤 옛 배치에서도 반드시 복구");
        assert!(w.visible(Pane::Ai));
        assert!(w.visible(Pane::Timeline));
    }

    /// 바구니가 없던 배치(2.3.0 까지 저장한 v2)를 열면: 있던 칸 · 탭 · 떠 있는 묶음 · 저장한 배치는 그대로, 새 패널만 기본 자리에
    #[test]
    fn workspace_old_layout_gets_basket_at_default_place() {
        let old_layout = serde_json::json!({"Split":{"horizontal":true,"ratio":0.3,"a":{"Pane":"Cue"},"b":{"Tabs":{"panes":["Live","Main"],"active":"Main","collapsed":false}}}});
        let s = serde_json::json!({"rsWorkspace":{"version":2,"active":"w1","locked":true,"layout":old_layout,
            "saved":[{"id":"w1","name":"예배","layout":old_layout,"floating":[{"pane":"Quick","position":[10.0,20.0],"size":[400.0,300.0]}]}],
            "floating":[{"pane":"Quick","position":[10.0,20.0],"size":[400.0,300.0]}]}});
        let w = Workspace::load(&s);
        assert_eq!(w.version, VERSION);
        assert!(w.locked);
        assert_eq!(w.active, "w1");
        assert_eq!(w.floating.len(), 1);
        assert!(w.visible(Pane::Basket));
        assert!(w.visible(Pane::Timeline));
        assert!(w.visible(Pane::Books));
        assert!(w.visible(Pane::Ai));
        assert!(w.visible(Pane::Sources));
        // Q3: 옛 배치에서 LIVE 가 Main 뒤 탭에 묻혀 있었어도 v4 로 열면 자동으로 꺼내 보이게 한다
        assert!(w.layout.as_ref().unwrap().rendered(Pane::Live), "LIVE 는 다른 탭 뒤에 가려지지 않아야 함");
        assert!(Workspace::valid_layout(&w.layout, &w.floating));
        // 한 번 넣은 뒤에는 사용자가 치운 것을 다시 넣지 않는다
        let mut x = w.clone();
        x.locked = false;
        x.toggle(Pane::Basket);
        assert!(!x.visible(Pane::Basket));
        assert!(!Workspace::load(&serde_json::json!({"rsWorkspace":x})).visible(Pane::Basket));
        // 바구니를 끌어 탭으로 묶고 떼어 띄우기 (다른 패널과 같은 규칙)
        let mut y = Workspace::default();
        y.move_to(Pane::Basket, Pane::Main, 4);
        assert!(y.group(Pane::Main).unwrap().contains(Pane::Basket));
        y.float(Pane::Basket);
        assert_eq!(y.floating.len(), 1);
        assert!(Workspace::valid_layout(&y.layout, &y.floating));
        assert_eq!(Workspace::load(&serde_json::json!({"rsWorkspace":y})), y);
    }

    #[test]
    fn workspace_last_panel_lock_restore() {
        let mut w = Workspace::default();
        for p in Pane::ALL {
            w.toggle(p)
        }
        assert_eq!(w.layout.as_ref().unwrap().count(), 1);
        assert!(w.visible(Pane::Live), "모두 꺼도 LIVE 는 절대 사라지지 않는다");
        for p in Pane::ALL {
            if !w.visible(p) {
                w.toggle(p)
            }
        }
        assert!(Pane::ALL.iter().all(|p| w.visible(*p)));
        w.locked = true;
        let old = w.clone();
        w.float(Pane::Cue);
        w.toggle(Pane::Cue);
        w.move_to(Pane::Cue, Pane::Main, 4);
        assert_eq!(old, w);
    }

    #[test]
    fn workspace_live_and_preview_broadcast_protection() {
        let mut w = Workspace::default();
        // LIVE 닫기 금지
        w.toggle(Pane::Live);
        assert!(w.visible(Pane::Live));
        // 미리보기 모드에서는 Preview 도 닫기 금지
        w.toggle_with_preview(Pane::Preview, true);
        assert!(w.visible(Pane::Preview));
        // 바로 송출 모드에서는 Preview 닫기 허용
        w.toggle_with_preview(Pane::Preview, false);
        assert!(!w.visible(Pane::Preview));
        // LIVE 위에 다른 패널을 가운데 탭(side=4)으로 놓아도 LIVE 가 가려지지 않는다(분할로 전환)
        w.move_to(Pane::Basket, Pane::Live, 4);
        assert!(w.layout.as_ref().unwrap().rendered(Pane::Live));
        assert_eq!(w.group(Pane::Live), Some(Node::Pane(Pane::Live)));
        // LIVE 를 다른 패널 묶음에 합치려 해도 가려지지 않는다
        w.merge_group(Pane::Quick, Pane::Live);
        assert!(w.layout.as_ref().unwrap().rendered(Pane::Live));
        // LIVE 는 접히지 않는다
        w.set_collapsed(Pane::Live, true);
        assert!(!w.is_collapsed(Pane::Live));
        // 잠금 중에도 기본 배치 되돌리기(긴급 복구)는 동작
        w.locked = true;
        w.reset_default();
        assert_eq!(w.active, "b-default");
        assert!(Pane::ALL.iter().all(|p| w.visible(*p)));
    }

    #[test]
    fn workspace_invalid() {
        let mut w = Workspace::default();
        w.layout = Some(Node::tabs(vec![Pane::Cue, Pane::Cue]));
        assert_eq!(
            Workspace::load(&serde_json::json!({"rsWorkspace":w})),
            Workspace::default()
        );
        w.layout = None;
        assert_eq!(
            Workspace::load(&serde_json::json!({"rsWorkspace":w})),
            Workspace::default()
        );
    }

    #[test]
    fn workspace_presets_management() {
        let mut w = Workspace::default();
        for (id, _) in Workspace::BUILTINS {
            w.select(id);
            assert_eq!(w.active, id);
            assert!(Workspace::valid_layout(&w.layout, &w.floating));
            assert!(Pane::ALL.iter().all(|p| w.visible(*p)), "{id} 에 표준 패널 모두 포함");
            assert!(w.layout.as_ref().unwrap().rendered(Pane::Live), "{id} 에서 LIVE 항상 보임");
        }
        // 옛 내장 id 호환
        for legacy in ["b-prep", "b-live", "b-simple"] {
            w.select(legacy);
            assert!(Workspace::valid_layout(&w.layout, &w.floating));
            assert!(w.layout.as_ref().unwrap().rendered(Pane::Live));
        }
        w.save_as("一");
        let a = w.active.clone();
        w.save_as("二");
        let b = w.active.clone();
        w.move_up(&b);
        assert_eq!(w.saved[0].id, b);
        assert_eq!(w.select_slot(3).as_deref(), Some("二"));
        w.rename_saved(&b, "주일 2부");
        assert_eq!(w.saved[0].name, "주일 2부");
        w.delete(&b);
        w.select(&a);
        assert_eq!(w.active, a);
    }

    #[test]
    fn workspace_group_float_os_merge_geometry() {
        let mut w = Workspace::default();
        let original = w.group(Pane::Quick).unwrap();
        w.float_group_os(Pane::Quick);
        assert_eq!(w.floating.len(), 1);
        assert!(w.floating[0].os_window);
        assert_eq!(w.floating[0].node(), original);
        w.floating[0].position = Some([-800.0, 42.0]);
        w.floating[0].size = Some([640.0, 480.0]);
        w.save_as("창 배치");
        assert_eq!(Workspace::load(&serde_json::json!({"rsWorkspace":w})), w);
        w.set_floating_os(Pane::Quick, false);
        assert!(!w.floating[0].os_window);
        w.merge_group(Pane::Quick, Pane::Main);
        assert!(w.floating.is_empty());
        assert!(w.group(Pane::Main).unwrap().contains(Pane::Ai));
        assert!(Workspace::valid_layout(&w.layout, &w.floating));
        w.float_group(Pane::Main);
        w.attach_group(Pane::Main);
        assert!(w.floating.is_empty());
        assert!(Workspace::valid_layout(&w.layout, &w.floating));
    }

    #[test]
    fn workspace_fold_resize_and_quick_fallback() {
        let mut a = Node::tabs(vec![Pane::Quick, Pane::Library]);
        let b = Node::Pane(Pane::Live);
        let mut ratio = 0.63;
        assert!(a.rendered(Pane::Quick));
        if let Node::Tabs { collapsed, .. } = &mut a {
            *collapsed = true;
        }
        Node::resize_ratio(&mut ratio, &a, &b, 0.1);
        assert_eq!(ratio, 0.63);
        assert!(!a.rendered(Pane::Quick));
        if let Node::Tabs { collapsed, .. } = &mut a {
            *collapsed = false;
        }
        Node::resize_ratio(&mut ratio, &a, &b, 0.4);
        assert_eq!(ratio, 0.4);
        let mut w = Workspace::default();
        assert!(w.quick_rendered());
        w.float_group(Pane::Quick);
        assert!(w.quick_rendered());
        w.toggle(Pane::Quick);
        assert!(!w.quick_rendered());
        assert!(w.visible(Pane::Stage));
    }

    #[test]
    fn workspace_group_lock_and_legacy_floating() {
        let mut w = Workspace::default();
        w.float(Pane::Quick);
        let legacy = serde_json::json!({"rsWorkspace": {"version":2,"active":"b-default","locked":false,"layout":w.layout,"saved":[],"floating":[{"pane":"Quick"}]}});
        let loaded = Workspace::load(&legacy);
        assert!(loaded.visible(Pane::Quick));
        assert!(!loaded.floating[0].os_window);
        w.locked = true;
        let old = w.clone();
        w.float_group(Pane::Cue);
        w.merge_group(Pane::Quick, Pane::Main);
        w.attach_group(Pane::Quick);
        assert_eq!(w, old);
        // 잠긴 상태에서도 떠 있는 창 닫기(attach_group_force)는 패널이 사라지지 않게 복귀
        w.attach_group_force(Pane::Quick);
        assert!(w.floating.is_empty() && w.visible(Pane::Quick));
    }

    #[test]
    fn workspace_legacy_unmodified_default_upgrades_to_v4() {
        let old = Workspace::legacy_default_v3().unwrap();
        let s = serde_json::json!({"rsWorkspace": {"version": 3, "active": "b-default", "locked": false, "layout": old, "saved": [], "floating": []}});
        let loaded = Workspace::load(&s);
        assert_eq!(loaded.layout, Workspace::builtin("b-default"));
        assert!(Pane::ALL.iter().all(|p| loaded.visible(*p)));
    }
}
