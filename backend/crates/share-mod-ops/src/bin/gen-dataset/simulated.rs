use super::dataset::write_dataset;
use serde_json::{Value, json};
use std::{
    io,
    path::{Path, PathBuf},
};

const CR02: [(&str, usize); 4] = [
    ("paper", 950_000),
    ("patent", 30_000),
    ("project", 15_000),
    ("award", 5_000),
];

const DEMO: [(&str, usize); 4] = [
    ("paper", 9_000),
    ("patent", 500),
    ("project", 300),
    ("award", 200),
];

pub(super) fn generate_cr02(root: &Path) -> io::Result<PathBuf> {
    write_dataset(
        root,
        "cr02-simulated-v1",
        "simulated",
        records(&CR02, "cr02", "CR02"),
    )
}

pub(crate) fn generate_demo(root: &Path) -> io::Result<PathBuf> {
    write_dataset(
        root,
        "demo-supplement-10000-v1",
        "simulated",
        records(&DEMO, "demo", "Demo"),
    )
}

fn records<'a>(
    counts: &'a [(&'a str, usize)],
    namespace: &'a str,
    label: &'a str,
) -> impl Iterator<Item = io::Result<Value>> + 'a {
    counts.iter().flat_map(move |&(kind, count)| {
        (1..=count).map(move |index| Ok(record(kind, index, namespace, label)))
    })
}

pub(super) fn person_name(label: &str, number: usize) -> String {
    let family = ["林", "陈", "张", "刘", "周", "李", "孙", "吴"];
    let given = [
        "子涵", "明远", "安宁", "思源", "亦辰", "清扬", "若云", "嘉禾",
    ];
    format!(
        "{label} {number:06} {}{}",
        family[number % 8],
        given[number / 8 % 8]
    )
}

fn record(kind: &str, index: usize, namespace: &str, label: &str) -> Value {
    let id = format!("{namespace}-v1-{kind}-{index:07}");
    let year = 2015 + (index % 12);
    let source_url = format!("https://example.test/share/{namespace}/{id}");
    let population = if namespace == "demo" { 1500 } else { 100_000 };
    let lead = index % population;
    let institution = |n: usize| format!("{label} Synthetic University {:03}", n % 100);
    let mut envelope = json!({
        "kind": kind, "source": format!("{namespace}_simulated"),
        "source_record_id": id, "source_url": source_url,
        "title": format!("{label} Synthetic {kind} {index:07}"),
        "data_scope": "simulated", "organizations_raw": institution(lead),
    });
    if kind == "paper" {
        // 相邻作者反复合作，跨团队合作者随轮次变化。每位作者的机构保持稳定。
        let author = |n: usize| {
            json!({
                "id": format!("{namespace}-author-{n}"), "display_name": person_name(label, n),
                "institutions": [{"id": format!("{namespace}-org-{}", n % 100), "display_name": institution(n)}]
            })
        };
        let partner = [11, 47, 149, 317, 509, 701][(index - 1) / population % 6];
        envelope["authors"] = json!([
            author(lead),
            author((lead + 1) % population),
            author((lead + partner) % population)
        ]);
        let topics = [
            "机器学习",
            "数据管理",
            "网络通信",
            "计算机视觉",
            "自然语言处理",
            "机器人",
            "软件工程",
            "分布式系统",
        ];
        let topic = (index / 7) % topics.len();
        envelope["source_fields"] = json!({
            "type": "article", "doi": format!("10.5555/share-simulated.{id}"), "publication_year": year, "publication_date": format!("{year}-01-01"),
            "venue": format!("{label} Synthetic Journal {:02}", index % 17),
            "keywords": [topics[topic], format!("算法{:02}", index % 31), format!("应用{:02}", index % 23)],
            "topics": [{"system":"share-simulated","version":"v1","code":format!("T{topic}"),"display_name":topics[topic]}]
        });
        return envelope;
    }
    envelope["persons"] = json!([
        person_name(label, lead),
        person_name(label, (lead + 1) % population)
    ]);
    envelope["source_fields"] = match kind {
        "patent" => {
            let serial = if namespace == "demo" {
                index
            } else {
                1_000_000 + index
            };
            let application = format!("CN{year}1{serial:07}.{}", serial % 10);
            envelope["application_number_raw"] = json!(application);
            json!({
                "application_number_raw": application, "publication_number_raw": format!("CN1{serial:08}B"),
                "application_date": format!("{year}-02-01"), "grant_date": format!("{year}-11-01"),
                "grant_evidence_url": source_url, "is_grant": true,
                "applicant_organizations": [institution(lead)], "rightsholder_organizations": [institution(lead)]
            })
        }
        "project" => {
            let code = format!("{label}-P-{index:07}");
            envelope["project_code"] = json!(code);
            json!({
                "project_code": code, "organization": institution(lead),
                "start_year": year, "start_date": format!("{year}-03-01"),
                "funder": format!("{label} Synthetic Funder")
            })
        }
        "award" => {
            envelope["award_year"] = json!(year);
            json!({
                "award_year": year, "award_category": "科技进步奖", "grade": "一等奖",
                "award_system": format!("{label} 模拟科学技术奖"),
                "official_entry_id": id, "release_status":"official"
            })
        }
        _ => unreachable!("数据集类型固定"),
    };
    envelope
}

#[cfg(test)]
mod tests {
    use super::super::dataset::write_records;
    use super::*;
    use sha2::{Digest, Sha256};

    #[test]
    fn cr02_has_required_distribution_and_stable_bytes() {
        assert_eq!(
            CR02.iter().map(|(_, count)| count).sum::<usize>(),
            1_000_000
        );
        assert_eq!(DEMO.iter().map(|(_, count)| count).sum::<usize>(), 10_000);
        let demo: Value = records(&DEMO, "demo", "Demo").next().unwrap().unwrap();
        assert_eq!(demo["source"], "demo_simulated");
        assert_eq!(demo["source_record_id"], "demo-v1-paper-0000001");
        let fixture = [("paper", 2), ("patent", 1), ("project", 1), ("award", 1)];
        let mut first = Vec::new();
        let mut second = Vec::new();
        let (digest, _) = write_records(&mut first, records(&fixture, "cr02", "CR02")).unwrap();
        assert_eq!(
            digest,
            write_records(&mut second, records(&fixture, "cr02", "CR02"))
                .unwrap()
                .0
        );
        assert_eq!(first, second);
        assert_eq!(digest, format!("{:x}", Sha256::digest(&first)));
        let records: Vec<Value> = first
            .split(|byte| *byte == b'\n')
            .filter(|line| !line.is_empty())
            .map(|line| serde_json::from_slice(line).unwrap())
            .collect();
        assert_eq!(records.len(), 5);
        assert!(records.iter().all(|row| row["data_scope"] == "simulated"));
        assert!(records.iter().all(|row| row["source_fields"].is_object()));
        assert_ne!(
            records[0]["source_record_id"],
            records[1]["source_record_id"]
        );
        assert!(records[2]["application_number_raw"].is_string());
        assert!(records[3]["project_code"].is_string());
        assert!(records[4]["award_year"].is_u64());
    }
}
