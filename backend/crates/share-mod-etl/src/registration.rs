//! 来源登记编号用于区分实例，适配器负责核对具体请求入口。
#[derive(sqlx::FromRow)]
pub(crate) struct Registration {
    pub source_code: String,
    pub name: String,
    pub entrypoints: Vec<String>,
    pub allowed_hosts: Vec<String>,
    pub acquisition_method: String,
}

impl Registration {
    pub fn adapter(&self) -> &str {
        let code = self.source_code.as_str();
        if code == "openalex_works" {
            return "openalex";
        }
        if matches!(
            code,
            "openalex" | "openalex_awards" | "lens_patents" | "nsf" | "cie_award"
        ) {
            return code;
        }
        for entry in &self.entrypoints {
            let Ok(url) = url::Url::parse(entry) else {
                continue;
            };
            match url.host_str() {
                Some("api.openalex.org") if url.path().starts_with("/awards") => {
                    return "openalex_awards";
                }
                Some("api.openalex.org") => return "openalex",
                Some("api.lens.org") => return "lens_patents",
                Some("api.nsf.gov") => return "nsf",
                Some("www.cie.org.cn" | "cie.org.cn") => return "cie_award",
                _ => (),
            }
        }
        let name = self.name.to_ascii_lowercase();
        if name.contains("openalex") {
            "openalex"
        } else if name.contains("nsf") {
            "nsf"
        } else if name == "cie"
            || name.contains("cie_award")
            || name.contains("cie award")
            || name.contains("中国电子学会")
        {
            "cie_award"
        } else {
            code
        }
    }
}

#[test]
fn adapter_uses_registered_host_or_name_without_replacing_instance_id() {
    let mut source = Registration {
        source_code: uuid::Uuid::new_v4().to_string(),
        name: "论文".into(),
        acquisition_method: "api".into(),
        entrypoints: vec!["https://api.openalex.org/works".into()],
        allowed_hosts: vec![],
    };
    assert_eq!(source.adapter(), "openalex");
    source.entrypoints[0] = "https://api.nsf.gov/services/v1/awards.json".into();
    assert_eq!(source.adapter(), "nsf");
    source.entrypoints[0] = "https://api.nsf.gov.example.org/".into();
    assert_eq!(source.adapter(), source.source_code);
    source.name = "CIE_Award".into();
    assert_eq!(source.adapter(), "cie_award");
    source.source_code = "openalex".into();
    assert_eq!(source.adapter(), "openalex");
}

#[test]
fn api_codes_and_hosts_agree() {
    let mut source = Registration {
        source_code: "custom".into(),
        name: "来源".into(),
        acquisition_method: "api".into(),
        entrypoints: vec![],
        allowed_hosts: vec![],
    };
    for (code, entry, expected) in [
        ("openalex_works", "", "openalex"),
        (
            "custom",
            "https://api.openalex.org/awards",
            "openalex_awards",
        ),
        (
            "custom",
            "https://api.lens.org/patent/search",
            "lens_patents",
        ),
        (
            "openalex_awards",
            "https://api.openalex.org",
            "openalex_awards",
        ),
        ("lens_patents", "", "lens_patents"),
    ] {
        source.source_code = code.into();
        source.entrypoints = vec![entry.into()];
        assert_eq!(source.adapter(), expected);
    }
}
