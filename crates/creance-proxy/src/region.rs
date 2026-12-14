//! The region a node's name says it is in.
//!
//! Subscriptions carry no region field: the name is all there is. This reads
//! a region out of a name — a flag emoji, a country's name in English or
//! Chinese, a few major cities, an upper-case two-letter code — and answers
//! `None` whenever the name does not say, or says two things at once. It is
//! what the name claims, not where the node is, and nothing here may be
//! shown as verified.

/// The 249 ISO 3166-1 alpha-2 codes, which is what a flag emoji spells
/// (checked against this Mac's `/usr/share/zoneinfo/iso3166.tab`, 2026-12-15).
const CODES: &str = "AD AE AF AG AI AL AM AO AQ AR AS AT AU AW AX AZ BA BB BD BE BF BG BH BI BJ BL BM BN BO BQ BR BS BT BV BW BY BZ CA CC CD CF CG CH CI CK CL CM CN CO CR CU CV CW CX CY CZ DE DJ DK DM DO DZ EC EE EG EH ER ES ET FI FJ FK FM FO FR GA GB GD GE GF GG GH GI GL GM GN GP GQ GR GS GT GU GW GY HK HM HN HR HT HU ID IE IL IM IN IO IQ IR IS IT JE JM JO JP KE KG KH KI KM KN KP KR KW KY KZ LA LB LC LI LK LR LS LT LU LV LY MA MC MD ME MF MG MH MK ML MM MN MO MP MQ MR MS MT MU MV MW MX MY MZ NA NC NE NF NG NI NL NO NP NR NU NZ OM PA PE PF PG PH PK PL PM PN PR PS PT PW PY QA RE RO RS RU RW SA SB SC SD SE SG SH SI SJ SK SL SM SN SO SR SS ST SV SX SY SZ TC TD TF TG TH TJ TK TL TM TN TO TR TT TV TW TZ UA UG UM US UY UZ VA VC VE VG VI VN VU WF WS YE YT ZA ZM ZW";

/// One region: its code, the two-letter spellings accepted as a whole
/// upper-case token in a name, and the names it goes by — countries in
/// English and Chinese, the cities node names are usually sold by. A region
/// whose code is also a common English word (`IN`, `IT`, `NO`…) takes no
/// token: its full names still find it.
struct Region {
    code: &'static str,
    tokens: &'static [&'static str],
    names: &'static [&'static str],
}

const REGIONS: &[Region] = &[
    Region {
        code: "HK",
        tokens: &["HK"],
        names: &["Hong Kong", "Hongkong", "香港", "港"],
    },
    Region {
        code: "MO",
        tokens: &["MO"],
        names: &["Macau", "Macao", "澳门", "澳門"],
    },
    Region {
        code: "TW",
        tokens: &["TW"],
        names: &["Taiwan", "台湾", "台灣", "Taipei", "台北"],
    },
    Region {
        code: "JP",
        tokens: &["JP"],
        names: &["Japan", "日本", "Tokyo", "Osaka", "东京", "大阪", "日"],
    },
    Region {
        code: "KR",
        tokens: &["KR"],
        names: &["Korea", "韩国", "韓國", "Seoul", "首尔", "首爾", "韩"],
    },
    Region {
        code: "SG",
        tokens: &["SG"],
        names: &["Singapore", "新加坡", "狮城", "獅城"],
    },
    Region {
        code: "US",
        tokens: &["US", "USA"],
        names: &[
            "United States",
            "America",
            "美国",
            "美國",
            "Los Angeles",
            "San Jose",
            "Seattle",
            "New York",
            "Dallas",
            "Chicago",
            "Washington",
            "Las Vegas",
            "Silicon Valley",
            "洛杉矶",
            "圣何塞",
            "西雅图",
            "纽约",
            "达拉斯",
            "芝加哥",
            "硅谷",
        ],
    },
    Region {
        code: "CA",
        tokens: &["CA"],
        names: &[
            "Canada",
            "加拿大",
            "Toronto",
            "Vancouver",
            "多伦多",
            "温哥华",
        ],
    },
    Region {
        code: "GB",
        tokens: &["GB", "UK"],
        names: &[
            "United Kingdom",
            "Britain",
            "England",
            "London",
            "英国",
            "倫敦",
            "伦敦",
        ],
    },
    Region {
        code: "DE",
        tokens: &["DE"],
        names: &["Germany", "德国", "德國", "Frankfurt", "法兰克福"],
    },
    Region {
        code: "FR",
        tokens: &["FR"],
        names: &["France", "法国", "法國", "Paris", "巴黎"],
    },
    Region {
        code: "NL",
        tokens: &["NL"],
        names: &[
            "Netherlands",
            "Holland",
            "荷兰",
            "荷蘭",
            "Amsterdam",
            "阿姆斯特丹",
        ],
    },
    Region {
        code: "CH",
        tokens: &["CH"],
        names: &["Switzerland", "瑞士", "Zurich", "苏黎世"],
    },
    Region {
        code: "SE",
        tokens: &["SE"],
        names: &["Sweden", "瑞典", "Stockholm"],
    },
    Region {
        code: "FI",
        tokens: &["FI"],
        names: &["Finland", "芬兰", "Helsinki"],
    },
    Region {
        code: "DK",
        tokens: &["DK"],
        names: &["Denmark", "丹麦", "Copenhagen"],
    },
    Region {
        code: "NO",
        tokens: &[],
        names: &["Norway", "挪威", "Oslo"],
    },
    Region {
        code: "ES",
        tokens: &["ES"],
        names: &["Spain", "西班牙", "Madrid"],
    },
    Region {
        code: "PT",
        tokens: &["PT"],
        names: &["Portugal", "葡萄牙", "Lisbon"],
    },
    Region {
        code: "IT",
        tokens: &[],
        names: &["Italy", "意大利", "Milan", "Rome", "米兰", "罗马"],
    },
    Region {
        code: "IE",
        tokens: &["IE"],
        names: &["Ireland", "爱尔兰", "Dublin", "都柏林"],
    },
    Region {
        code: "AT",
        tokens: &[],
        names: &["Austria", "奥地利", "Vienna", "维也纳"],
    },
    Region {
        code: "AU",
        tokens: &["AU"],
        names: &[
            "Australia",
            "澳大利亚",
            "澳洲",
            "Sydney",
            "Melbourne",
            "悉尼",
            "墨尔本",
        ],
    },
    Region {
        code: "PL",
        tokens: &["PL"],
        names: &["Poland", "波兰", "Warsaw"],
    },
    Region {
        code: "CZ",
        tokens: &["CZ"],
        names: &["Czechia", "Czech", "捷克", "Prague"],
    },
    Region {
        code: "TR",
        tokens: &["TR"],
        names: &["Turkey", "Türkiye", "土耳其", "Istanbul", "伊斯坦布尔"],
    },
    Region {
        code: "IN",
        tokens: &[],
        names: &["India", "印度", "Mumbai", "Delhi"],
    },
    Region {
        code: "RU",
        tokens: &["RU"],
        names: &["Russia", "俄罗斯", "Moscow", "莫斯科"],
    },
    Region {
        code: "UA",
        tokens: &["UA"],
        names: &["Ukraine", "乌克兰"],
    },
    Region {
        code: "AE",
        tokens: &["AE"],
        names: &["United Arab Emirates", "UAE", "阿联酋", "Dubai", "迪拜"],
    },
    Region {
        code: "SA",
        tokens: &["SA"],
        names: &["Saudi Arabia", "沙特", "Riyadh"],
    },
    Region {
        code: "QA",
        tokens: &["QA"],
        names: &["Qatar", "卡塔尔", "Doha"],
    },
    Region {
        code: "IL",
        tokens: &["IL"],
        names: &["Israel", "以色列", "Tel Aviv"],
    },
    Region {
        code: "ZA",
        tokens: &["ZA"],
        names: &["South Africa", "南非", "Johannesburg"],
    },
    Region {
        code: "BR",
        tokens: &["BR"],
        names: &["Brazil", "巴西", "Sao Paulo"],
    },
    Region {
        code: "AR",
        tokens: &["AR"],
        names: &["Argentina", "阿根廷", "Buenos Aires"],
    },
    Region {
        code: "CL",
        tokens: &["CL"],
        names: &["Chile", "智利"],
    },
    Region {
        code: "MX",
        tokens: &["MX"],
        names: &["Mexico", "墨西哥"],
    },
    Region {
        code: "TH",
        tokens: &["TH"],
        names: &["Thailand", "泰国", "Bangkok", "曼谷"],
    },
    Region {
        code: "VN",
        tokens: &["VN"],
        names: &["Vietnam", "越南", "Hanoi", "Ho Chi Minh"],
    },
    Region {
        code: "MY",
        tokens: &["MY"],
        names: &["Malaysia", "马来西亚", "Kuala Lumpur", "吉隆坡"],
    },
    Region {
        code: "PH",
        tokens: &["PH"],
        names: &["Philippines", "菲律宾", "Manila"],
    },
    Region {
        code: "ID",
        tokens: &["ID"],
        names: &["Indonesia", "印尼", "印度尼西亚", "Jakarta"],
    },
    Region {
        code: "NZ",
        tokens: &["NZ"],
        names: &["New Zealand", "新西兰", "Auckland"],
    },
    Region {
        code: "LU",
        tokens: &["LU"],
        names: &["Luxembourg", "卢森堡"],
    },
    Region {
        code: "BE",
        tokens: &[],
        names: &["Belgium", "比利时", "Brussels"],
    },
    Region {
        code: "HU",
        tokens: &["HU"],
        names: &["Hungary", "匈牙利"],
    },
    Region {
        code: "RO",
        tokens: &["RO"],
        names: &["Romania", "罗马尼亚"],
    },
    Region {
        code: "GR",
        tokens: &["GR"],
        names: &["Greece", "希腊"],
    },
    Region {
        code: "EG",
        tokens: &["EG"],
        names: &["Egypt", "埃及"],
    },
    Region {
        code: "NG",
        tokens: &["NG"],
        names: &["Nigeria", "尼日利亚"],
    },
    Region {
        code: "KE",
        tokens: &["KE"],
        names: &["Kenya", "肯尼亚"],
    },
    Region {
        code: "KH",
        tokens: &["KH"],
        names: &["Cambodia", "柬埔寨"],
    },
    Region {
        code: "MM",
        tokens: &["MM"],
        names: &["Myanmar", "缅甸"],
    },
    Region {
        code: "BD",
        tokens: &["BD"],
        names: &["Bangladesh", "孟加拉"],
    },
    Region {
        code: "LK",
        tokens: &["LK"],
        names: &["Sri Lanka", "斯里兰卡"],
    },
    Region {
        code: "NP",
        tokens: &["NP"],
        names: &["Nepal", "尼泊尔"],
    },
    Region {
        code: "KZ",
        tokens: &["KZ"],
        names: &["Kazakhstan", "哈萨克斯坦"],
    },
];

/// The ISO 3166-1 alpha-2 code a node's name says, when it says one thing.
pub fn of(name: &str) -> Option<&'static str> {
    match said_by(name) {
        Said::One(code) => Some(code),
        Said::Nothing | Said::Several => None,
    }
}

/// What a name says about its region.
#[derive(Debug, PartialEq, Eq)]
enum Said {
    Nothing,
    One(&'static str),
    /// Two different regions: a relay, a continent, or a name that cannot
    /// be read. Not a region.
    Several,
}

fn said_by(name: &str) -> Said {
    let mut codes: Vec<&'static str> = Vec::new();
    let mut hear = |code: &'static str| {
        if !codes.contains(&code) {
            codes.push(code);
        }
    };
    for code in flags(name) {
        hear(code);
    }
    let lowered = name.to_lowercase();
    let tokens: Vec<&str> = name
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|t| !t.is_empty())
        .collect();
    for region in REGIONS {
        for word in region.names {
            if is_cjk(word) {
                if name.contains(word) {
                    hear(region.code);
                }
            } else if contains_word(&lowered, &word.to_lowercase()) {
                hear(region.code);
            }
        }
        if region.tokens.iter().any(|token| tokens.contains(token)) {
            hear(region.code);
        }
    }
    match codes.as_slice() {
        [] => Said::Nothing,
        [one] => Said::One(one),
        _ => Said::Several,
    }
}

/// The codes a name's flag emojis spell.
fn flags(name: &str) -> impl Iterator<Item = &'static str> + use<'_> {
    let mut chars = name.chars().peekable();
    std::iter::from_fn(move || {
        while let Some(c) = chars.next() {
            let first = c as u32;
            if !(0x1F1E6..=0x1F1FF).contains(&first) {
                continue;
            }
            let second = chars.peek().copied()? as u32;
            if !(0x1F1E6..=0x1F1FF).contains(&second) {
                continue;
            }
            chars.next();
            let letters = [
                b'A' + (first - 0x1F1E6) as u8,
                b'A' + (second - 0x1F1E6) as u8,
            ];
            // A pair that spells no country (AA, ZZ, XK…) is decoration: it
            // ends the pair, not the name — a region may still be said
            // further on.
            let Some(code) = CODES
                .split_whitespace()
                .find(|known| known.as_bytes() == letters)
            else {
                continue;
            };
            // Subscriptions raise the U.S. Minor Outlying Islands' flag for
            // the United States as often as its own; read it the same way.
            return Some(if code == "UM" { "US" } else { code });
        }
        None
    })
}

fn is_cjk(word: &str) -> bool {
    word.chars()
        .any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c) || ('\u{3400}'..='\u{4DBF}').contains(&c))
}

/// Whether `needle` is in `haystack` as a whole word — both in lower case,
/// and whatever touches it is not a letter or a digit.
fn contains_word(haystack: &str, needle: &str) -> bool {
    let mut from = 0;
    while let Some(at) = haystack[from..].find(needle) {
        let start = from + at;
        let end = start + needle.len();
        let before = haystack[..start].chars().next_back();
        let after = haystack[end..].chars().next();
        let edges = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
        if edges(before) && edges(after) {
            return true;
        }
        from = end;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn region(name: &str) -> Option<String> {
        of(name).map(str::to_owned)
    }

    #[test]
    fn a_name_saying_one_region_is_heard() {
        for (name, code) in [
            ("🇭🇰 HK-01", Some("HK")),
            ("Hong Kong 01", Some("HK")),
            ("HONGKONG-IEPL", Some("HK")),
            ("香港 01", Some("HK")),
            ("港|隧道|01", Some("HK")),
            ("🇺🇸 US | Los Angeles 2x", Some("US")),
            ("USA-LA-01", Some("US")),
            ("美国 洛杉矶", Some("US")),
            ("日本东京 01", Some("JP")),
            ("Tokyo-01", Some("JP")),
            ("Seoul", Some("KR")),
            ("🇬🇧 UK London", Some("GB")),
            ("England", Some("GB")),
            ("新加坡", Some("SG")),
            ("Frankfurt", Some("DE")),
            ("Sydney", Some("AU")),
            ("🇦🇺", Some("AU")),
            // The other flag raised for the United States.
            ("🇺🇲 US 01", Some("US")),
            ("🇺🇸🇺🇲 01", Some("US")),
            ("IPLC-日本", Some("JP")),
            ("台湾台北", Some("TW")),
            ("Russia Moscow", Some("RU")),
            ("vn-01", None),
            ("JP-Osaka", Some("JP")),
            ("Tokyo，Japan", Some("JP")),
            // A flag pair that is no country does not end the name (176).
            ("🇦🇦🇯🇵 01", Some("JP")),
            ("🇽🇽 relay 🇭🇰", Some("HK")),
        ] {
            assert_eq!(region(name), code.map(str::to_owned), "{name}");
        }
    }

    #[test]
    fn a_name_saying_two_regions_or_nothing_is_not_a_region() {
        for name in [
            "US via JP",
            "🇺🇸 → 🇯🇵",
            "香港-日本",  // a relay sold by both ends
            "EU-01",      // a continent
            "Premium 01", // nothing
            "IEPL-01",
            "AI 优化 01", // AI is Anguilla's code, and not what this says
            "IT-01",      // Italy's code, and the word
            "IN-01",      // India's code, and the word
            "NO-01",
            "AT-01",
            "BGP-01",
            "us-in-01", // lower case: words, not codes
            "my-01",
            "id-01",
            "",     // nothing at all
            "🇺🇸🇯🇵", // two flags
        ] {
            assert_eq!(region(name), None, "{name}");
        }
    }

    #[test]
    fn a_region_whose_code_is_a_word_is_still_found_by_its_name() {
        assert_eq!(region("Italy Milan"), Some("IT".to_owned()));
        assert_eq!(region("India Mumbai"), Some("IN".to_owned()));
        assert_eq!(region("Norway Oslo"), Some("NO".to_owned()));
        assert_eq!(region("🇮🇳 01"), Some("IN".to_owned()));
        assert_eq!(region("Austria Vienna"), Some("AT".to_owned()));
    }

    #[test]
    fn a_word_is_not_found_inside_another_word() {
        // "us" in "Russia", "in" in "Finland", "it" in "Tokyo" are letters,
        // not regions.
        assert_eq!(region("Russia"), Some("RU".to_owned()));
        assert_eq!(region("Finland"), Some("FI".to_owned()));
        assert_eq!(region("Tokyo"), Some("JP".to_owned()));
        assert_eq!(region("American 01"), None);
    }

    #[test]
    fn every_region_code_is_a_code_and_the_table_has_no_duplicates() {
        let codes: Vec<&str> = CODES.split_whitespace().collect();
        assert_eq!(codes.len(), 249, "every ISO 3166-1 alpha-2 code, once");
        for region in REGIONS {
            assert!(codes.contains(&region.code), "{}", region.code);
        }
        let mut sorted: Vec<&str> = REGIONS.iter().map(|r| r.code).collect();
        sorted.sort_unstable();
        let unique: Vec<&str> = {
            let mut u = sorted.clone();
            u.dedup();
            u
        };
        assert_eq!(sorted.len(), unique.len(), "a region listed twice");
    }
}
