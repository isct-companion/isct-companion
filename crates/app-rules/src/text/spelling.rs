//! What a typed word that nothing contains was meant to be: a Chinese term in
//! the Japanese the catalog prints, or a Latin word a letter or two off.
//! Codes and Japanese words are never guessed at.
use crate::text::search::{has_word, searchable, SearchText};
use std::cmp::Reverse;
use std::collections::HashMap;

/// Chinese terms (and one Japanese short form) the catalog prints otherwise, a longer one before
/// any it contains; `searchable`, which writes 德 as 徳.
const TERMS: [(&str, &str); 52] = [
    ("操作系统", "オペレーティングシステム"),
    ("人工智能", "人工知能"),
    ("机器学习", "機械学習"),
    ("深度学习", "深層学習"),
    ("线性代数", "線形代数"),
    ("电磁学", "電磁気学"),
    ("微积分", "微分積分"),
    ("微積分", "微分積分"),
    ("数据库", "データベース"),
    ("计算机", "計算機"),
    ("机器人", "ロボット"),
    ("半导体", "半導体"),
    ("热力学", "熱力学"),
    ("线性", "線形"),
    ("概率", "確率"),
    ("统计", "統計"),
    ("图像", "画像"),
    ("数据", "データ"),
    ("算法", "アルゴリズム"),
    ("编程", "プログラミング"),
    ("程序", "プログラム"),
    ("信息", "情報"),
    ("网络", "ネットワーク"),
    ("电路", "回路"),
    ("电气", "電気"),
    ("电子", "電子"),
    ("控制", "制御"),
    ("优化", "最適化"),
    ("分析", "解析"),
    ("几何", "幾何"),
    ("经济", "経済"),
    ("历史", "歴史"),
    ("实验", "実験"),
    ("练习", "演習"),
    ("建筑", "建築"),
    ("机械", "機械"),
    ("结构", "構造"),
    ("传热", "伝熱"),
    ("有机", "有機"),
    ("无机", "無機"),
    ("环境", "環境"),
    ("设计", "設計"),
    ("语言", "言語"),
    ("英语", "英語"),
    ("日语", "日本語"),
    ("徳语", "ドイツ語"),
    ("法语", "フランス語"),
    ("汉语", "中国語"),
    ("中文", "中国語"),
    ("概论", "概論"),
    ("基础", "基礎"),
    ("应用", "応用"),
];

/// Words shorter than this name too many things to guess at.
const SHORTEST: usize = 4;
/// From this length on, two letters may be off.
const LONG: usize = 8;

/// The Latin words a catalog prints, and how often.
#[derive(Default)]
pub(crate) struct Words(HashMap<String, u32>);

impl Words {
    pub(crate) fn new<'a>(texts: impl Iterator<Item = &'a SearchText>) -> Self {
        let mut words: HashMap<String, u32> = HashMap::new();
        for word in texts
            .flat_map(|text| {
                let printed = text.printed();
                printed.split(|letter: char| !letter.is_ascii_alphabetic())
            })
            .filter(|word| word.len() >= SHORTEST)
        {
            match words.get_mut(word) {
                Some(count) => *count += 1,
                None => {
                    words.insert(word.to_owned(), 1);
                }
            }
        }
        Self(words)
    }

    /// The closest word, of equally close ones the most printed.
    fn closest(&self, typed: &str) -> Option<&str> {
        let latin = typed.chars().all(|letter| letter.is_ascii_alphabetic());
        if !latin || typed.len() < SHORTEST {
            return None;
        }
        let off = if typed.len() < LONG { 1 } else { 2 };
        self.0
            .iter()
            .filter(|(word, _)| word.len().abs_diff(typed.len()) <= off)
            .map(|(word, count)| (strsim::osa_distance(word, typed), Reverse(count), word))
            .filter(|(distance, ..)| *distance <= off)
            .min()
            .map(|(_, _, word)| word.as_str())
    }
}

/// `typed` with each word that is not `known` as the catalog spells it. None
/// when nothing changes.
pub(crate) fn respelled(
    typed: &str,
    words: &Words,
    known: impl Fn(&str) -> bool,
) -> Option<String> {
    let mut changed = false;
    let spelled: Vec<String> = typed
        .split_whitespace()
        .map(|word| {
            if known(word) {
                return word.to_owned();
            }
            let translated = TERMS
                .iter()
                .fold(word.to_owned(), |word, (chinese, japanese)| word.replace(chinese, japanese));
            let meant = if translated != word && known(&translated) {
                Some(translated)
            } else {
                words.closest(word).map(str::to_owned)
            };
            changed |= meant.is_some();
            meant.unwrap_or_else(|| word.to_owned())
        })
        .collect();
    changed.then(|| spelled.join(" "))
}

/// `typed` in the words that `texts` print, for a search that keeps no word
/// table: one is built only for a word none of them contains.
pub(crate) fn spelled_as(typed: &str, texts: &[&SearchText]) -> String {
    let typed = searchable(typed);
    let known = |word: &str| has_word(texts.iter().copied(), word);
    if typed.split_whitespace().all(known) {
        return typed;
    }
    respelled(&typed, &Words::new(texts.iter().copied()), known).unwrap_or(typed)
}
