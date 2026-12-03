//! 枚举、缓存和显式刷新系统及当前用户可用字体。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use fontique::{Blob, Collection, CollectionOptions, SourceCache};
use std::collections::HashSet;
use std::path::Path;
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
#[cfg(all(windows, not(miri)))]
use std::{env, fs, path::PathBuf};

static NEXT_FONT_CATALOG_GENERATION: AtomicU64 = AtomicU64::new(0);

/// 将共享默认标记转换为“由字体角色提供默认值”，避免把标记送入后端查询。
pub(crate) fn requested_family(family: Option<&str>) -> Option<&str> {
    match family {
        None | Some(caret_doc::DEFAULT_FONT_FAMILY) => None,
        Some(family) => Some(family),
    }
}

/// 字体目录条目。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontFamily {
    /// 系统报告的字体族名。
    pub name: String,
}

/// 字体目录创建或刷新错误。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FontCatalogError {
    /// 系统字体后端未返回任何可用字体。
    Empty,
    /// 进程内字体目录代际编号耗尽。
    GenerationExhausted,
    /// 显式字体路径不存在或无法读取为文件/目录。
    InvalidPath(String),
}

impl std::fmt::Display for FontCatalogError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => formatter.write_str("layout.font_catalog_empty"),
            Self::GenerationExhausted => {
                formatter.write_str("layout.font_catalog_generation_exhausted")
            }
            Self::InvalidPath(path) => {
                write!(formatter, "layout.font_catalog_invalid_path: {path}")
            }
        }
    }
}

impl std::error::Error for FontCatalogError {}

/// 缓存系统字体和已加载字体数据；输入/塑形路径不会扫描目录。
#[derive(Clone)]
pub struct FontCatalog {
    pub(crate) font_context: parley::FontContext,
    generation: u64,
    #[cfg(not(miri))]
    cached_default_fallbacks: HashSet<fontique::Script>,
    families: Vec<FontFamily>,
    font_paths: Option<Vec<std::path::PathBuf>>,
    pub(crate) family_names_lowercase: Arc<HashSet<String>>,
}

impl FontCatalog {
    /// 普通构建枚举当前系统与用户字体；Miri 下仅装载仓库内置字体。
    pub fn system() -> Result<Self, FontCatalogError> {
        Self::build()
    }

    /// 从调用方指定的字体文件或目录构造非系统字体目录。
    ///
    /// 输入路径必须指向存在的字体文件或目录，否则返回 `InvalidPath`；没有可读字体面时返回 `Empty`。
    /// 不扫描系统字体，只加载这些路径可发现的字体，并注册应用内置的代码与数学字体。
    pub fn from_paths(
        paths: impl IntoIterator<Item = impl AsRef<Path>>,
    ) -> Result<Self, FontCatalogError> {
        let paths = paths
            .into_iter()
            .map(|path| path.as_ref().to_path_buf())
            .collect::<Vec<_>>();
        if paths.is_empty() {
            return Err(FontCatalogError::Empty);
        }
        Self::build_from_paths(paths)
    }

    fn build_from_paths(paths: Vec<std::path::PathBuf>) -> Result<Self, FontCatalogError> {
        for path in &paths {
            let path = path.as_path();
            let metadata = std::fs::metadata(path)
                .map_err(|_| FontCatalogError::InvalidPath(path.display().to_string()))?;
            if !metadata.is_file() && !metadata.is_dir() {
                return Err(FontCatalogError::InvalidPath(path.display().to_string()));
            }
        }
        let mut collection = Collection::new(CollectionOptions {
            shared: false,
            system_fonts: false,
        });
        collection.load_fonts_from_paths(&paths);
        if collection.family_names().next().is_none() {
            return Err(FontCatalogError::Empty);
        }
        register_embedded_fonts(&mut collection);
        let mut family_ids = collection.family_ids().collect::<Vec<_>>();
        family_ids.sort_by_cached_key(|id| {
            collection
                .family_name(*id)
                .unwrap_or_default()
                .to_lowercase()
        });
        for generic in [
            parley::GenericFamily::SystemUi,
            parley::GenericFamily::SansSerif,
            parley::GenericFamily::Serif,
            parley::GenericFamily::Monospace,
        ] {
            collection.set_generic_families(generic, family_ids.iter().copied());
        }
        if let Some(math_family) = collection.family_id(caret_font_roles::DEFAULT_MATH_FONT_FAMILY)
        {
            collection.set_generic_families(parley::GenericFamily::Math, [math_family].into_iter());
        }
        Self::from_collection(collection, Some(paths))
    }

    /// 当前目录中的唯一 Fontique 字体面数，按 source 和 face index 去重。
    pub fn face_count(&mut self) -> usize {
        unique_face_count(&mut self.font_context.collection)
    }

    /// 原子重建目录与字体数据缓存；旧目录在新目录构建完成前仍保持有效。
    pub fn refresh(&mut self) -> Result<u64, FontCatalogError> {
        let replacement = if let Some(paths) = &self.font_paths {
            Self::build_from_paths(paths.clone())?
        } else {
            Self::build()?
        };
        *self = replacement;
        Ok(self.generation)
    }

    /// 当前字体目录代际，用于失效受字体变化影响的布局缓存。
    pub const fn generation(&self) -> u64 {
        self.generation
    }

    /// 返回按 Unicode 小写键排序且去重的字体族快照。
    pub fn families(&self) -> &[FontFamily] {
        &self.families
    }

    /// 借用由此目录拥有的 Parley 字体上下文；塑形和高层布局共享同一字体集合与缓存。
    pub(crate) fn parley_context(&mut self) -> &mut parley::FontContext {
        &mut self.font_context
    }

    /// 缓存未被 Fontique 跟踪的语言所使用的脚本默认回退。
    #[cfg(not(miri))]
    pub(crate) fn cache_default_fallback(
        &mut self,
        script: icu_locale_core::subtags::Script,
        language: Option<&str>,
    ) {
        // 这些脚本没有带区域信息的默认键。其他脚本的显式语言可能与无语言
        // 查询共用默认槽，保留 Fontique 对这些查询的求值顺序。
        if !matches!(script.as_str(), "Latn" | "Cyrl" | "Grek" | "Hira") {
            return;
        }
        let Ok(script) = fontique::Script::parse(script.as_str()) else {
            return;
        };
        let selector = fontique::FallbackKey::from((script, language.unwrap_or_default()));
        if selector.is_tracked() || !self.cached_default_fallbacks.insert(script) {
            return;
        }
        // 未跟踪的语言已被 Fontique 归一化为无语言查询。以受跟踪的脚本键记住相同结果，
        // 包括空结果，避免后续段落再次访问系统字体后端。
        let collection = &mut self.font_context.collection;
        let families: Vec<_> = collection.fallback_families(script).collect();
        collection.set_fallbacks(script, families.into_iter());
    }

    fn build() -> Result<Self, FontCatalogError> {
        Self::from_collection(build_font_collection()?, None)
    }

    fn from_collection(
        collection: Collection,
        font_paths: Option<Vec<std::path::PathBuf>>,
    ) -> Result<Self, FontCatalogError> {
        let generation = NEXT_FONT_CATALOG_GENERATION
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
                current.checked_add(1)
            })
            .map_err(|_| FontCatalogError::GenerationExhausted)?
            + 1;
        let mut font_context = parley::FontContext {
            collection,
            source_cache: SourceCache::new(Default::default()),
        };
        let mut families: Vec<_> = font_context
            .collection
            .family_names()
            .map(|name| FontFamily {
                name: name.to_owned(),
            })
            .collect();
        families.sort_by_cached_key(|family| family.name.to_lowercase());
        families.dedup_by(|left, right| left.name.eq_ignore_ascii_case(&right.name));
        if families.is_empty() {
            return Err(FontCatalogError::Empty);
        }
        let family_names_lowercase = families
            .iter()
            .map(|family| family.name.to_lowercase())
            .collect();
        Ok(Self {
            font_context,
            generation,
            #[cfg(not(miri))]
            cached_default_fallbacks: HashSet::new(),
            families,
            font_paths,
            family_names_lowercase: Arc::new(family_names_lowercase),
        })
    }
}

fn unique_face_count(collection: &mut Collection) -> usize {
    let family_ids = collection.family_ids().collect::<Vec<_>>();
    let mut faces = HashSet::new();
    for family_id in family_ids {
        if let Some(family) = collection.family(family_id) {
            faces.extend(
                family
                    .fonts()
                    .iter()
                    .map(|font| (font.source().id(), font.index())),
            );
        }
    }
    faces.len()
}

#[cfg(not(miri))]
fn build_font_collection() -> Result<Collection, FontCatalogError> {
    let mut collection = Collection::new(CollectionOptions {
        shared: false,
        system_fonts: true,
    });
    collection.load_system_fonts();
    if collection.family_names().next().is_none() {
        return Err(FontCatalogError::Empty);
    }
    register_embedded_fonts(&mut collection);
    #[cfg(windows)]
    collection.load_fonts_from_paths(installed_font_paths());
    Ok(collection)
}

#[cfg(miri)]
fn build_font_collection() -> Result<Collection, FontCatalogError> {
    // Miri 解释执行字体注册的代价较高。每个目录仍拥有自己的查询和来源缓存。
    static BUNDLED_COLLECTION: std::sync::OnceLock<Result<Collection, FontCatalogError>> =
        std::sync::OnceLock::new();
    BUNDLED_COLLECTION
        .get_or_init(|| {
            let mut collection = Collection::new(CollectionOptions {
                shared: false,
                system_fonts: false,
            });
            register_embedded_fonts(&mut collection);
            let code_family = collection
                .family_id(caret_font_roles::DEFAULT_CODE_FONT_FAMILY)
                .ok_or(FontCatalogError::Empty)?;
            let math_family = collection
                .family_id(caret_font_roles::DEFAULT_MATH_FONT_FAMILY)
                .ok_or(FontCatalogError::Empty)?;
            for generic in [
                parley::GenericFamily::SystemUi,
                parley::GenericFamily::SansSerif,
                parley::GenericFamily::Serif,
                parley::GenericFamily::Monospace,
            ] {
                collection.set_generic_families(generic, [code_family].into_iter());
            }
            collection.set_generic_families(parley::GenericFamily::Math, [math_family].into_iter());
            Ok(collection)
        })
        .clone()
}

fn register_embedded_fonts(collection: &mut Collection) {
    for face in caret_font_roles::default_code_font_faces() {
        let data: Arc<dyn AsRef<[u8]> + Send + Sync> = Arc::new(face.bytes);
        collection.register_fonts(Blob::new(data), None);
    }
    let math_font: Arc<dyn AsRef<[u8]> + Send + Sync> =
        Arc::new(caret_font_roles::default_math_font());
    collection.register_fonts(Blob::new(math_font), None);
}

/// DirectWrite 返回进程缓存的系统集合；显式刷新时再扫描 Windows 标准字体目录，纳入新安装字体。
#[cfg(all(windows, not(miri)))]
fn installed_font_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Some(windows) = env::var_os("WINDIR") {
        paths.push(PathBuf::from(windows).join("Fonts"));
    }
    if let Some(local_app_data) = env::var_os("LOCALAPPDATA") {
        paths.push(PathBuf::from(local_app_data).join("Microsoft/Windows/Fonts"));
    }

    let mut fonts = Vec::new();
    for directory in paths {
        let Ok(entries) = fs::read_dir(directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let supported = path
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| {
                    matches!(
                        extension.to_ascii_lowercase().as_str(),
                        "ttf" | "otf" | "ttc" | "otc"
                    )
                });
            if supported {
                fonts.push(path);
            }
        }
    }
    fonts.sort();
    fonts
}

#[cfg(all(test, not(miri)))]
mod tests {
    use super::FontCatalog;
    use std::path::PathBuf;

    #[test]
    fn explicit_font_catalog_refresh_keeps_its_non_system_paths()
    -> Result<(), Box<dyn std::error::Error>> {
        let font_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../resources/fonts/code/jetbrains-mono");
        let mut catalog = FontCatalog::from_paths([font_dir])?;
        let generation = catalog.generation();
        let family_names = catalog
            .families()
            .iter()
            .map(|family| family.name.clone())
            .collect::<Vec<_>>();
        assert!(catalog.face_count() >= 6);
        assert!(catalog.families().iter().any(|family| {
            family
                .name
                .eq_ignore_ascii_case(caret_font_roles::DEFAULT_CODE_FONT_FAMILY)
        }));
        assert!(catalog.families().iter().any(|family| {
            family
                .name
                .eq_ignore_ascii_case(caret_font_roles::DEFAULT_MATH_FONT_FAMILY)
        }));

        assert!(catalog.refresh()? > generation);
        assert_eq!(
            catalog
                .families()
                .iter()
                .map(|family| family.name.clone())
                .collect::<Vec<_>>(),
            family_names
        );
        assert!(catalog.face_count() >= 6);
        Ok(())
    }

    #[test]
    fn explicit_font_catalog_rejects_missing_paths() {
        let missing = std::env::temp_dir().join("caret-font-catalog-missing-path");
        assert!(matches!(
            FontCatalog::from_paths([missing]),
            Err(super::FontCatalogError::InvalidPath(_))
        ));
    }

    #[test]
    fn cache_does_not_preempt_a_script_with_a_localized_default()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut catalog = FontCatalog::system()?;
        let latin = fontique::Script::from_bytes(*b"Latn");
        let han = fontique::Script::from_bytes(*b"Hani");
        // 英语对此脚本未被跟踪，但同一默认槽也用于显式的简体中文。
        assert!(!fontique::FallbackKey::from((han, "en")).is_tracked());
        assert!(fontique::FallbackKey::from((han, "zh-CN")).is_default());
        catalog.cache_default_fallback("Hani".parse()?, Some("en"));
        assert!(!catalog.cached_default_fallbacks.contains(&han));

        catalog.cache_default_fallback("Latn".parse()?, Some("fr-FR"));
        assert!(catalog.cached_default_fallbacks.contains(&latin));
        catalog.refresh()?;
        assert!(catalog.cached_default_fallbacks.is_empty());
        Ok(())
    }
}
