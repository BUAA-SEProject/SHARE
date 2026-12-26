//! 分析时合并词形，保留原词供检索使用。
pub(crate) fn is_noise_keyword(word: &str) -> bool {
    !(2..=60).contains(&word.chars().count())
        || word.chars().all(char::is_numeric)
        || matches!(
            word,
            "china"
                | "chinese"
                | "beijing"
                | "shanghai"
                | "shenzhen"
                | "guangzhou"
                | "guangdong"
                | "zhejiang"
                | "jiangsu"
                | "hong kong"
                | "taiwan"
                | "macau"
                | "wuhan"
                | "chengdu"
                | "nanjing"
                | "hangzhou"
                | "tianjin"
                | "united states"
                | "usa"
                | "u.s."
                | "u.s.a."
                | "united kingdom"
                | "uk"
                | "japan"
                | "india"
                | "germany"
                | "france"
                | "europe"
                | "asia"
                | "australia"
                | "canada"
                | "korea"
                | "south korea"
                | "singapore"
                | "global"
                | "worldwide"
                | "中国"
                | "我国"
                | "北京"
                | "北京市"
                | "上海"
                | "深圳"
                | "广东"
                | "浙江"
                | "江苏"
                | "国家"
                | "国际"
                | "全球"
                | "全国"
                | "新时代"
                | "高质量发展"
                | "older adults"
                | "elderly"
                | "sex differences"
                | "gender differences"
                | "age differences"
                | "human"
                | "humans"
                | "female"
                | "male"
                | "adult"
                | "adults"
                | "aged"
                | "children"
                | "adolescents"
                | "animals"
                | "mice"
                | "rats"
                | "patients"
                | "patient"
                | "animal"
                | "mouse"
                | "rat"
                | "child"
                | "adolescent"
                | "women"
                | "men"
                | "risk factor"
                | "case studies"
                | "clinical trials"
                | "modeling"
                | "assessment"
                | "diagnosis"
                | "treatment"
                | "therapy"
                | "outcomes"
                | "characteristics"
                | "distribution"
                | "dynamics"
                | "efficiency"
                | "accuracy"
                | "stability"
                | "现状"
                | "对策"
                | "实证"
                | "理论"
                | "实践"
                | "影响因素"
                | "综述"
                | "评价"
                | "产品"
                | "用途"
                | "使用"
                | "整理"
                | "治理"
                | "功能"
                | "当代价值"
                | "优化路径"
                | "内在"
                | "协同"
                | "形成"
                | "比较"
                | "经验"
                | "中国应对"
                | "推广"
                | "技术创新"
                | "工程"
                | "建立"
                | "创建"
                | "发病"
                | "应用推广"
                | "系列装备"
                | "创新"
                | "发现"
                | "器件"
                | "复杂场景"
                | "大规模"
                | "大规模产业化"
                | "干预策略"
                | "标准体系"
                | "分子"
                | "临床"
                | "程序产品"
                | "制作"
                | "risk factors"
                | "prevalence"
                | "mortality"
                | "prognosis"
                | "case study"
                | "case report"
                | "review"
                | "systematic review"
                | "meta-analysis"
                | "literature review"
                | "cross-sectional study"
                | "retrospective study"
                | "clinical trial"
                | "randomized controlled trial"
                | "questionnaire"
                | "survey"
                | "study"
                | "research"
                | "analysis"
                | "model"
                | "models"
                | "method"
                | "methods"
                | "system"
                | "systems"
                | "design"
                | "application"
                | "applications"
                | "performance"
                | "evaluation"
                | "development"
                | "framework"
                | "algorithm"
                | "algorithms"
                | "optimization"
                | "simulation"
                | "experiment"
                | "experiments"
                | "approach"
                | "technique"
                | "techniques"
                | "technology"
                | "data"
                | "process"
                | "control"
                | "detection"
                | "prediction"
                | "classification"
                | "recognition"
                | "identification"
                | "measurement"
                | "mechanism"
                | "properties"
                | "effect"
                | "effects"
                | "impact"
                | "influence"
                | "factor"
                | "factors"
                | "strategy"
                | "strategies"
                | "policy"
                | "governance"
                | "management"
                | "方法"
                | "装置"
                | "系统"
                | "设备"
                | "电子设备"
                | "存储介质"
                | "计算机设备"
                | "可读存储介质"
                | "计算机可读存储介质"
                | "控制方法"
                | "处理方法"
                | "检测方法"
                | "生成方法"
                | "优化方法"
                | "预测方法"
                | "识别方法"
                | "测量方法"
                | "制备方法"
                | "制造方法"
                | "构建方法"
                | "训练方法"
                | "测试方法"
                | "通信方法"
                | "传输方法"
                | "调节方法"
                | "定位方法"
                | "评估方法"
                | "分析方法"
                | "计算方法"
                | "确定方法"
                | "获取方法"
                | "研究"
                | "技术"
                | "应用"
                | "分析"
                | "设计"
                | "制备"
                | "优化"
                | "控制"
                | "检测"
                | "识别"
                | "预测"
                | "一种"
                | "及其"
                | "基于"
                | "用于"
                | "以及"
                | "结构"
                | "组件"
                | "部件"
                | "单元"
                | "模块"
                | "机构"
                | "平台"
                | "终端"
                | "芯片系统"
                | "核心技术"
                | "关键技术"
                | "研发与应用"
                | "技术及应用"
        )
}

pub(crate) fn canonicalize_keyword(raw: &str) -> String {
    // 氮化镓的化学式和生成对抗网络的缩写只有大小写不同。
    if raw.trim() == "GaN" {
        return "GaN".into();
    }
    let word = raw
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    ALIASES
        .iter()
        .find_map(|(alias, name)| (*alias == word).then(|| name.to_string()))
        .unwrap_or(word)
}

// 标题抽取保留的 36 种固定拼写。
pub(crate) const ABBREVIATIONS: &[&str] = &[
    "5G", "6G", "SLAM", "MEMS", "FPGA", "CMOS", "RISC-V", "OLED", "LED", "SiC", "GaN", "LLM",
    "LLMs", "AI", "IoT", "UAV", "UAVs", "Wi-Fi", "MIMO", "OFDM", "InSAR", "CNN", "GNN", "GAN",
    "NLP", "GPU", "ASIC", "MRI", "DNA", "RNA", "mRNA", "CRISPR", "EEG", "3D打印", "PM2.5", "CO2",
];

pub(crate) const ALIASES: &[(&str, &str)] = &[
    ("large language model", "large language models"),
    ("llm", "large language models"),
    ("llms", "large language models"),
    (
        "multimodal large language model",
        "multimodal large language models",
    ),
    ("mllm", "multimodal large language models"),
    ("mllms", "multimodal large language models"),
    ("vision-language model", "vision-language models"),
    ("vision language model", "vision-language models"),
    ("vision language models", "vision-language models"),
    ("vlm", "vision-language models"),
    ("vlms", "vision-language models"),
    ("diffusion model", "diffusion models"),
    ("transformer model", "transformer models"),
    ("transformers", "transformer models"),
    (
        "convolutional neural network",
        "convolutional neural networks",
    ),
    ("cnn", "convolutional neural networks"),
    ("cnns", "convolutional neural networks"),
    ("graph neural network", "graph neural networks"),
    ("gnn", "graph neural networks"),
    ("gnns", "graph neural networks"),
    ("deep neural network", "deep neural networks"),
    ("dnn", "deep neural networks"),
    ("dnns", "deep neural networks"),
    ("recurrent neural network", "recurrent neural networks"),
    ("rnn", "recurrent neural networks"),
    ("rnns", "recurrent neural networks"),
    (
        "generative adversarial network",
        "generative adversarial networks",
    ),
    ("gan", "generative adversarial networks"),
    ("gans", "generative adversarial networks"),
    ("lithium-ion battery", "lithium-ion batteries"),
    ("li-ion battery", "lithium-ion batteries"),
    ("li-ion batteries", "lithium-ion batteries"),
    ("lithium ion batteries", "lithium-ion batteries"),
    ("lithium ion battery", "lithium-ion batteries"),
    ("sodium-ion battery", "sodium-ion batteries"),
    ("solar cell", "solar cells"),
    ("fuel cell", "fuel cells"),
    ("internet of things (iot)", "internet of things"),
    ("iot", "internet of things"),
    ("unmanned aerial vehicle", "unmanned aerial vehicles"),
    ("uav", "unmanned aerial vehicles"),
    ("uavs", "unmanned aerial vehicles"),
    ("autonomous vehicle", "autonomous driving"),
    ("autonomous vehicles", "autonomous driving"),
    ("covid-19", "covid-19 pandemic"),
    ("sars-cov-2", "covid-19 pandemic"),
    (
        "natural language processing (nlp)",
        "natural language processing",
    ),
    ("nlp", "natural language processing"),
    ("machine learning (ml)", "machine learning"),
    ("deep learning (dl)", "deep learning"),
    ("reinforcement learning (rl)", "reinforcement learning"),
    ("artificial intelligence (ai)", "artificial intelligence"),
    ("大模型", "大语言模型"),
    ("锂电池", "锂离子电池"),
];

fn display_word(word: &str, interior: bool) -> String {
    match word {
        "llm" => "LLM",
        "llms" => "LLMs",
        "ai" => "AI",
        "sql" => "SQL",
        "shap" => "SHAP",
        "xgboost" => "XGBoost",
        "iot" => "IoT",
        "gnn" => "GNN",
        "cnn" => "CNN",
        "nlp" => "NLP",
        "uav" => "UAV",
        "uavs" => "UAVs",
        "5g" => "5G",
        "6g" => "6G",
        "wi-fi" => "Wi-Fi",
        "pm2.5" => "PM2.5",
        "covid-19" => "COVID-19",
        "co2" => "CO2",
        "h2" => "H2",
        "rgb" => "RGB",
        "3d" => "3D",
        "2d" => "2D",
        "4d" => "4D",
        "mri" => "MRI",
        "ct" => "CT",
        "dna" => "DNA",
        "rna" => "RNA",
        "mrna" => "mRNA",
        "crispr" => "CRISPR",
        "gan" => "GAN",
        "rl" => "RL",
        "drl" => "DRL",
        "vlm" => "VLM",
        "vlms" => "VLMs",
        "mllm" => "MLLM",
        "eeg" => "EEG",
        "fpga" => "FPGA",
        "gpu" => "GPU",
        "asic" => "ASIC",
        "cmos" => "CMOS",
        "mems" => "MEMS",
        "oled" => "OLED",
        "led" => "LED",
        "sic" => "SiC",
        "li-ion" => "Li-ion",
        "ph" => "pH",

        "GaN" => "GaN",
        "of" | "in" | "for" | "and" | "on" | "to" | "with" | "by" | "at" | "from" | "as"
        | "the" | "a" | "an"
            if interior =>
        {
            word
        }
        _ if word.contains('-') => {
            return word
                .split('-')
                .map(|part| display_word(part, false))
                .collect::<Vec<_>>()
                .join("-");
        }
        _ => {
            let mut s = word.to_string();
            if let Some(first) = s.get_mut(..1) {
                first.make_ascii_uppercase();
            }
            return s;
        }
    }
    .into()
}

pub(crate) fn format_display_label(keyword: &str) -> String {
    let words: Vec<_> = keyword.split_whitespace().collect();
    words
        .iter()
        .enumerate()
        .map(|(i, word)| display_word(word, i > 0 && i + 1 < words.len()))
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn removes_only_standalone_noise() {
        for word in [
            "中国",
            "patient",
            "case studies",
            "影响因素",
            "stability",
            "older adults",
            "usa",
            "1234",
            "测",
            "电子设备",
            &"x".repeat(61),
        ] {
            assert!(is_noise_keyword(word));
        }
        for word in [
            "covid-19 pandemic",
            "graph neural networks",
            "diffusion models",
            "lithium-ion batteries",
            "中国古代史",
        ] {
            assert!(!is_noise_keyword(word));
        }
    }
    #[test]
    fn merges_variants_and_formats_academic_terms() {
        for (word, canonical, label) in [
            (
                " Large  Language MODEL ",
                "large language models",
                "Large Language Models",
            ),
            (
                "RNNs",
                "recurrent neural networks",
                "Recurrent Neural Networks",
            ),
            ("sql", "sql", "SQL"),
            ("LLMs", "large language models", "Large Language Models"),
            ("GNN", "graph neural networks", "Graph Neural Networks"),
            (
                "Li-ion battery",
                "lithium-ion batteries",
                "Lithium-Ion Batteries",
            ),
            ("SARS-CoV-2", "covid-19 pandemic", "COVID-19 Pandemic"),
            (" 锂电池 ", "锂离子电池", "锂离子电池"),
            ("大模型", "大语言模型", "大语言模型"),
            ("IoT", "internet of things", "Internet of Things"),
        ] {
            assert_eq!(canonicalize_keyword(word), canonical);
            assert_eq!(format_display_label(canonical), label);
        }
        assert_eq!(
            format_display_label("ai for wi-fi and mrna with sic"),
            "AI for Wi-Fi and mRNA with SiC"
        );
        assert_eq!(format_display_label(&canonicalize_keyword("GaN")), "GaN");
        assert_eq!(
            canonicalize_keyword("GAN"),
            "generative adversarial networks"
        );
    }
}
