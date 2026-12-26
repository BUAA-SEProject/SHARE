//! 标题抽取使用固定词表，优先保留最长的专业术语。缺少依据时允许少于两个词。
use crate::normalize::normalize;
use aho_corasick::{AhoCorasick, MatchKind};
use std::sync::LazyLock;

// 同一行按领域排列。英文多词术语用下划线分隔单词。
const TERMS: &str = "
人工智能 生成式人工智能 机器学习 深度学习 强化学习 深度强化学习 迁移学习 联邦学习 对比学习 表征学习 自监督学习 半监督学习 无监督学习 多任务学习 元学习 因果推断 知识蒸馏 模型压缩 模型量化 模型剪枝
大语言模型 多模态大语言模型 大模型 语言模型 视觉语言模型 扩散模型 生成对抗网络 卷积神经网络 神经网络 图神经网络 循环神经网络 深度神经网络 脉冲神经网络 图卷积网络 注意力机制 知识图谱 自然语言处理 信息抽取 机器翻译 情感分析 命名实体识别 问答系统 推荐系统 检索增强生成 提示学习
计算机视觉 目标检测 目标跟踪 图像识别 图像处理 图像分割 医学图像 语义分割 实例分割 图像重建 图像融合 图像增强 超分辨率 人脸识别 模式识别 行为识别 语音识别 语音合成 声纹识别 多模态融合 特征提取 三维重建 数据挖掘 知识发现 异常检测 时序预测 高质量数据集 质量评估
大数据 云计算 边缘计算 雾计算 分布式计算 高性能计算 并行计算 量子计算 数据库 分布式存储 存储器 操作系统 虚拟现实 增强现实 混合现实 数字孪生 区块链 智能合约 隐私保护 网络安全 信息安全 数据安全 软件工程 程序分析 软件测试 物联网 工业互联网 下一代互联网 源地址验证 无线传感器网络 传感器网络
无线通信 移动通信 卫星通信 光纤通信 光通信 水声通信 量子通信 蜂窝网络 无线网络 网络切片 空天地一体化 车联网 通感一体化 多址接入 波束赋形 信道估计 信道编码 频谱感知 频谱分配 干扰抑制 资源分配 功率控制 路由协议 智能超表面 无线覆盖 射频识别 射频系统 相控阵天线 天线阵列 毫米波 太赫兹 微波雷达 激光雷达 合成孔径雷达 雷达成像 雷达信号 信号处理 数字信号处理
集成电路 模拟集成电路 数字集成电路 超大规模集成电路 集成电路设计 电子设计自动化 设计自动化 片上系统 片上网络 神经形态计算 存算一体 光刻胶 光刻机 先进封装 芯片封装 芯片设计 半导体 功率半导体 半导体器件 场效应晶体管 晶体管 光电探测器 二极管 发光二极管 微机电系统 模数转换器 数模转换器 功率放大器 射频前端 振荡器 滤波器 微控制器 传感器 压力传感器 生物传感器 光纤传感器
机器人 工业机器人 柔性机器人 模块化机器人 移动机器人 水下机器人 仿生机器人 医疗机器人 手术机器人 机械臂 机械手 人机交互 人机协作 具身智能 运动规划 路径规划 轨迹规划 轨迹跟踪 运动控制 姿态控制 鲁棒控制 自适应控制 模型预测控制 最优控制 故障诊断 状态估计 多智能体 协同控制 编队控制 自主导航 惯性导航 组合导航 卫星导航 同步定位与建图 数据融合 多传感器融合 自动驾驶 无人驾驶 智能驾驶 智能网联汽车 智能交通 环境感知 车道线检测 行人检测 驾驶行为
无人机 无人机集群 无人飞行器 飞行器 飞行控制 固定翼无人机 旋翼无人机 航空发动机 涡轮叶片 燃气轮机 火箭发动机 运载火箭 航天器 空间站 空间机械臂 航天遥感 卫星遥感 遥感图像 遥感影像 高光谱遥感 高光谱成像 高光谱探测 光谱成像 静止轨道 低轨卫星 卫星星座 北斗卫星导航系统 北斗导航 空气动力学 气动弹性 高超声速 湍流 流体力学 计算流体力学 风洞试验 空中交通
新能源 可再生能源 新能源汽车 电动汽车 动力电池 锂电池 锂离子电池 锂硫电池 钠离子电池 固态电池 全固态电池 燃料电池 氢燃料电池 质子交换膜 太阳能电池 钙钛矿太阳能电池 光伏发电 风力发电 海上风电 风力机 氢能 电解水制氢 储氢 储能 储能系统 电化学储能 超级电容器 正极材料 负极材料 电解液 固态电解质 热失控 电池管理系统 荷电状态 热管理 能量管理 综合能源系统 智能电网 微电网 配电网 电力系统 电力电子 变压器 逆变器 变流器 永磁同步电机 无线充电 无线电能传输 最大功率点跟踪
荧光成像 荧光传感器 遮光帽 真菌毒素 离子化检测器 极化极 滤光片 光谱检测 多环芳烃 荧光检测器 单细胞 膜蛋白 定量检测 光纤 光纤耦合 光纤激光器 激光器 激光管 激光光源 光度计 多波长光度计 光谱仪 光学成像 非线性光学 光子晶体 光波导 光学薄膜 等离激元 超材料 超表面 光催化 电催化 催化剂 纳米催化 纳米颗粒 纳米粒子 纳米材料 纳米结构 二维材料 石墨烯 碳纳米管 碳纤维 碳化硅 氮化镓 氮化硅 氧化石墨烯 二氧化钛 钙钛矿 量子点 复合材料 高分子材料 聚合物 生物材料 水凝胶 气凝胶 聚烯烃 凝聚态 电池隔膜 超宽带 多语种 智能语音 金属有机框架 高熵合金 铝合金 钛合金 镁合金 高温合金 不锈钢 陶瓷材料 耐腐蚀性 疲劳寿命 断裂韧性 力学性能 微观组织 相变材料 晶体结构 缺陷检测 表面改性 自组装
生物医学 生物信息学 合成生物学 分子生物学 细胞生物学 免疫学 基因组学 蛋白质组学 代谢组学 转录组学 单细胞测序 高通量测序 基因编辑 基因表达 基因治疗 细胞治疗 干细胞 免疫细胞 肿瘤微环境 肿瘤免疫 免疫治疗 靶向治疗 放射治疗 抗体药物 药物递送 药物筛选 药物设计 分子对接 分子动力学 生物标志物 细胞凋亡 细胞自噬 氧化应激 信号通路 肠道菌群 微生物组 病毒感染 新型冠状病毒 疫苗 核酸检测 蛋白质结构 组织工程 神经科学 脑机接口 脑电信号 磁共振成像 超声成像 医学影像 精准医疗 计算机辅助诊断 临床诊断 心血管疾病 冠心病 高血压 糖尿病 阿尔茨海默病 帕金森病 脑卒中 肺癌 肝癌 乳腺癌 结直肠癌 中医药 中药活性成分
气候变化 碳中和 碳达峰 碳排放 碳足迹 碳捕集 碳封存 碳交易 温室气体 二氧化碳 空气污染 大气污染 颗粒物 环境监测 生态系统 生态修复 生物多样性 土壤污染 土壤修复 水污染 水处理 污水处理 废水处理 饮用水 水资源 地下水 海洋环境 固体废物 垃圾分类 循环经济 可持续发展 植物激素 固相萃取 精准农业 作物育种 粮食安全
智能制造 机械制造 增材制造 三维打印 激光加工 激光熔覆 数控机床 精密加工 焊接工艺 轴承 齿轮箱 结构健康监测 无损检测 振动控制 流固耦合 有限元 有限元分析 拓扑优化 多目标优化 优化算法 遗传算法 粒子群优化 蒙特卡洛方法 混凝土 钢筋混凝土 钢结构 装配式建筑 岩土工程 桥梁结构 隧道工程 地震响应 抗震性能 地质灾害 高速铁路 高速列车 轨道交通 城市交通 交通流 交通安全 交通拥堵 城市规划 城市更新
产业链 供应链韧性 绿色转型 市值管理 人力资本 社会资本 网络嵌入 贸易摩擦 外商撤资 数字货币 商业银行 动态因子模型 即时预测 上市公司 舆情风险 经济后果 数字经济 经济增长 产业结构 产业升级 数字化转型 企业创新 技术创新 创新绩效 绿色创新 绿色金融 金融科技 普惠金融 金融风险 系统性风险 风险管理 资本市场 股票市场 货币政策 财政政策 公司治理 供应链 供应链管理 供应链金融 平台经济 数字化平台 共享经济 电子商务 消费者行为 用户行为 品牌营销 机制设计 环境行为 市场竞争 劳动力市场 国际贸易 区域经济
公共治理 社会治理 基层治理 数字治理 城市治理 环境治理 公共政策 政策评估 社会保障 养老服务 人口老龄化 乡村振兴 城乡融合 应急管理 公共卫生 健康管理 社交媒体 网络舆情 信息传播 舆情分析 教育公平 高等教育 在线教育 教育技术 心理健康 认知心理学 文化遗产 非物质文化遗产 数字人文 知识产权
artificial_intelligence machine_learning deep_learning reinforcement_learning graph_neural_networks large_language_model large_language_models computer_vision natural_language_processing internet_of_things solar_cells lithium-ion_batteries climate_change renewable_energy supply_chain quantum_computing
";

const ABBREVIATIONS: &[&str] = &[
    "ESG", "5G", "6G", "SLAM", "MEMS", "FPGA", "CMOS", "RISC-V", "OLED", "LED", "SiC", "GaN",
    "LLM", "LLMs", "AI", "IoT", "UAV", "UAVs", "Wi-Fi", "MIMO", "OFDM", "InSAR", "CNN", "GNN",
    "GAN", "NLP", "GPU", "ASIC", "MRI", "DNA", "RNA", "mRNA", "CRISPR", "EEG", "3D打印", "PM2.5",
    "CO2",
];
static EXACT: LazyLock<AhoCorasick> = LazyLock::new(|| {
    AhoCorasick::builder()
        .match_kind(MatchKind::LeftmostLongest)
        .build(ABBREVIATIONS)
        .expect("固定缩写词表")
});

static DICTIONARY: LazyLock<(Vec<String>, AhoCorasick)> = LazyLock::new(|| {
    let terms: Vec<_> = TERMS
        .split_whitespace()
        .map(|s| s.replace('_', " "))
        .collect();
    let matcher = AhoCorasick::builder()
        .match_kind(MatchKind::LeftmostLongest)
        .ascii_case_insensitive(true)
        .build(&terms)
        .expect("固定术语词表");
    (terms, matcher)
});

fn han(c: char) -> bool {
    ('\u{3400}'..='\u{9fff}').contains(&c)
}

fn phrase(text: &str) -> Option<&str> {
    let mut term = text.trim();
    let mut changed = true;
    while changed {
        let before = term;
        for prefix in [
            "一种",
            "用于",
            "基于",
            "面向",
            "关于",
            "新型",
            "高效",
            "高精度",
            "智能化",
            "采用",
            "实现",
        ] {
            term = term.strip_prefix(prefix).unwrap_or(term).trim();
        }
        for suffix in [
            "关键技术研发与应用",
            "关键技术与应用",
            "关键技术及应用",
            "关键技术及产业化",
            "技术及应用",
            "研发与应用",
            "机理与调控研究",
            "关键技术",
            "核心技术",
            "技术研究",
            "研究",
            "研发",
            "及其",
            "制备方法",
            "控制方法",
            "处理方法",
            "检测方法",
            "测量方法",
            "制造方法",
            "方法",
            "装置",
            "系统",
            "设备",
            "技术",
            "机理",
            "机制",
            "调控",
            "应用",
            "设计",
            "性能",
            "结构",
            "分析",
            "优化",
            "制备",
        ] {
            term = term.strip_suffix(suffix).unwrap_or(term).trim();
        }
        changed = term != before;
    }
    if !(2..=8).contains(&term.chars().count())
        || !term.chars().all(han)
        || [
            "项目",
            "基金",
            "等奖",
            "发明奖",
            "进步奖",
            "介质",
            "国家",
            "本发明",
            "本实用新型",
            "一种",
            "有关",
            "相关",
            "新型",
            "模块",
            "组件",
            "单元",
            "部件",
            "装置",
            "电子设备",
            "计算机设备",
            "终端",
            "平台",
            "控制",
            "治理路径",
            "产业化",
            "规模化",
            "装备",
            "关键",
            "核心",
            "关键技术",
            "芯片",
            "调控",
            "调节",
            "相关性",
            "有效性",
            "视角",
            "路径",
            "方法",
            "策略",
            "技术",
            "系统",
            "研究",
            "检测",
            "识别",
            "预测",
            "测试",
            "获取",
            "生成",
            "构建",
            "评估",
            "实现",
            "确定",
            "传输",
            "训练",
            "计算",
            "测量",
            "制造",
            "通信",
            "定位",
            "处理",
            "存储",
            "可读",
            "计算机可读",
            "电子",
            "计算机",
            "影响",
            "作用",
            "及其",
            "高质量发展",
            "现状",
            "对策",
            "实证",
            "理论",
            "实践",
            "问题",
            "影响因素",
            "中国",
            "我国",
            "产品",
            "用途",
            "使用",
            "整理",
            "治理",
            "功能",
            "当代价值",
            "优化路径",
            "内在",
            "协同",
            "形成",
            "比较",
            "经验",
            "中国应对",
            "推广",
            "技术创新",
            "工程",
            "建立",
            "创建",
            "发病",
            "应用推广",
            "系列装备",
            "创新",
            "发现",
            "器件",
            "复杂场景",
            "大规模",
            "大规模产业化",
            "干预策略",
            "标准体系",
            "分子",
            "临床",
            "程序产品",
            "制作",
        ]
        .contains(&term)
        || [
            "基金",
            "项目",
            "等奖",
            "发明奖",
            "进步奖",
            "科学奖",
            "存储介质",
        ]
        .iter()
        .any(|s| term.ends_with(s))
    {
        return None;
    }
    Some(term)
}

/// 只用标题中的领域证据，避免将资助方和奖励等级当作技术主题。
pub fn extract_for_achievement(kind: &str, title: &str) -> Vec<String> {
    if kind == "paper" && !title.chars().any(han) {
        return vec![];
    }
    let text = normalize(title);
    let (terms, matcher) = &*DICTIONARY;
    let mut result = Vec::new();
    let mut hits: Vec<_> = matcher
        .find_iter(&text)
        .map(|hit| (hit, terms[hit.pattern().as_usize()].as_str()))
        .chain(
            EXACT
                .find_iter(&text)
                .map(|hit| (hit, ABBREVIATIONS[hit.pattern().as_usize()])),
        )
        .collect();
    hits.sort_unstable_by_key(|(hit, _)| hit.start());
    for (hit, term) in hits {
        if matches!(term, "5G" | "6G") && text[..hit.start()].ends_with('.') {
            continue;
        }
        // 英文缩写必须是完整单词，避免将 training 中的 ai 误认为人工智能。
        if term.is_ascii()
            && (text[..hit.start()].ends_with(|c: char| c.is_ascii_alphanumeric())
                || text[hit.end()..].starts_with(|c: char| c.is_ascii_alphanumeric()))
        {
            continue;
        }
        if !result.iter().any(|existing| existing == term) {
            result.push(term.to_owned());
            if result.len() == 5 {
                break;
            }
        }
    }
    if result.len() < 2 && text.chars().any(han) {
        let mut body = text.as_str();
        for marker in [
            "及其控制方法",
            "设备及存储介质",
            "关键技术研发与应用",
            "机理与调控研究",
            "及其制备方法",
            "方法及装置",
            "关键技术与应用",
        ] {
            if let Some((head, _)) = body.split_once(marker) {
                body = head;
            }
        }
        let body = body
            .replace("以及", "、")
            .replace("及其", "、")
            .replace("面向", "、")
            .replace("基于", "、")
            .replace("用于", "、");
        for part in body.split([
            '的', '与', '和', '及', '、', '，', ',', '。', '；', '：', ':', '-', '(', ')', ' ',
            '《', '》', '“', '”', '/',
        ]) {
            if let Some(term) = phrase(part)
                && !result
                    .iter()
                    .any(|known| known.contains(term) || term.contains(known))
            {
                result.push(term.to_string());
                if result.len() == 5 {
                    break;
                }
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn longest_distinct_terms_and_ascii_boundaries() {
        assert!(
            TERMS
                .split_whitespace()
                .collect::<std::collections::HashSet<_>>()
                .len()
                >= 350
        );
        assert_eq!(
            extract_for_achievement("patent", "基于图神经网络的图神经网络与深度强化学习"),
            ["图神经网络", "深度强化学习"]
        );
        assert_eq!(
            extract_for_achievement("project", "Training skilled teams on FPGA and RISC-V"),
            ["FPGA", "RISC-V"]
        );
        assert_eq!(
            extract_for_achievement("patent", "5G、6G、MEMS、CMOS、OLED、LED"),
            ["5G", "6G", "MEMS", "CMOS", "OLED"]
        );
        assert_eq!(
            extract_for_achievement("patent", "GAN与GaN、SiC、LLM及AI"),
            ["GAN", "GaN", "SiC", "LLM", "AI"]
        );
        assert_eq!(
            extract_for_achievement("paper", "A study of deep learning"),
            Vec::<String>::new()
        );
        assert_eq!(
            extract_for_achievement("paper", "基于SLAM的机器人导航"),
            ["SLAM", "机器人"]
        );
    }
    #[test]
    fn abbreviations_respect_case_and_decimal_boundaries() {
        for title in [
            "0.5g",
            "0.6g/L",
            "0.5G",
            "0.6G/L",
            "led to",
            "ai gan sic esg",
        ] {
            assert!(
                extract_for_achievement("project", title).is_empty(),
                "{title}"
            );
        }
        assert_eq!(
            extract_for_achievement("project", "LED and 5G with Deep Learning"),
            ["LED", "5G", "deep learning"]
        );
    }

    #[test]
    fn repeated_affixes_and_quoted_phrases() {
        assert_eq!(phrase("一种高精度用于汽车"), Some("汽车"));
        assert_eq!(phrase("汽车研究方法"), Some("汽车"));
        assert_eq!(
            extract_for_achievement("project", "《极地冰盖》/“冰层消融”与我国的现状及对策"),
            ["极地冰盖", "冰层消融"]
        );
    }

    #[test]
    fn archived_titles() {
        // real-seed-487-v1 与海淀获奖目录中的题名。
        for (kind, title, expected) in [
            (
                "patent",
                "一种分时顺序出光LED光源的多波长光度计",
                vec!["LED", "多波长光度计"],
            ),
            (
                "patent",
                "一种在线固相萃取全类别植物激素的装置及方法",
                vec!["固相萃取", "植物激素"],
            ),
            (
                "project",
                "基于人工智能的金融科技平台用户行为分析与机制设计",
                vec!["人工智能", "金融科技", "用户行为", "机制设计"],
            ),
            (
                "award",
                "基于智能超表面的无线覆盖增强技术",
                vec!["智能超表面", "无线覆盖"],
            ),
            (
                "award",
                "射频系统设计自动化关键技术与应用",
                vec!["射频系统", "设计自动化"],
            ),
        ] {
            assert_eq!(extract_for_achievement(kind, title), expected);
        }
    }
    #[test]
    fn technical_phrases_without_administrative_labels() {
        for (title, expected) in [
            (
                "一种基于声场聚焦的液滴分选方法及装置、电子设备及存储介质",
                vec!["声场聚焦", "液滴分选"],
            ),
            (
                "面向极地冰盖的冰层消融机理与调控研究",
                vec!["极地冰盖", "冰层消融"],
            ),
            (
                "微孔曝气与藻群调节关键技术研发与应用",
                vec!["微孔曝气", "藻群调节"],
            ),
            ("国家自然科学基金、面上项目、二等奖、技术发明奖", vec![]),
            ("一种控制方法、装置、电子设备及计算机可读存储介质", vec![]),
        ] {
            assert_eq!(
                extract_for_achievement("project", title),
                expected,
                "{title}"
            );
        }
    }
}
