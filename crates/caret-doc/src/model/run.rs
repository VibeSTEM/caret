//! 定义 Run 文本及 Run 局部直接格式属性。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// 一个连续文本 Run；`props` 保存 Run 局部直接格式属性。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    pub text: String,
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default, deserialize_with = "deserialize_props")]
    pub props: BTreeMap<String, Value>,
    #[serde(
        flatten,
        deserialize_with = "super::deserialize_empty_extra",
        serialize_with = "super::serialize_empty_extra"
    )]
    pub extra: BTreeMap<String, Value>,
}

impl Run {
    /// 返回正文和数学文本共用的直接下划线状态。
    pub fn has_underline(&self) -> bool {
        self.props.get("underline") == Some(&Value::Bool(true))
    }
}

fn deserialize_props<'de, D>(deserializer: D) -> Result<BTreeMap<String, Value>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let mut props = BTreeMap::<String, Value>::deserialize(deserializer)?;
    // 关闭下划线与缺省同义，读入时归一化，编辑和保存只需处理一种关闭状态。
    if props.get("underline") == Some(&Value::Bool(false)) {
        props.remove("underline");
    }
    Ok(props)
}
