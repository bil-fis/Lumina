//! `.mproj` XML project manifest parsing.
//!
//! The format mirrors `csproj`: `<PropertyGroup>` elements carry scalar
//! settings and `<ItemGroup>` elements carry references.

use std::fmt;
use std::fs;
use std::path::Path;

use roxmltree::Document;

/// Kind of output produced by a project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputType {
    /// Native executable.
    Exe,
    /// Library assembly.
    Library,
}

/// `[package]`-equivalent metadata from `<Name>`, `<Version>`, etc.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageSection {
    /// Project name.
    pub name: String,
    /// Package version.
    pub version: String,
    /// Language edition.
    pub edition: String,
    /// Authors.
    pub authors: Vec<String>,
}

/// Project layout settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectSection {
    /// Output type (`Exe` or `Library`).
    pub output_type: OutputType,
    /// Source files or directories, relative to the project directory.
    pub sources: Vec<String>,
}

/// Assembly identity settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssemblySection {
    /// Assembly name; defaults to `package.name`.
    pub name: String,
}

/// Build target settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildSection {
    /// Optional target triple such as `windows-x64`.
    pub target: Option<String>,
    /// Optional runtime mode such as `self-contained`.
    pub runtime: Option<String>,
    /// Whether to embed the runtime in a single executable.
    pub single_file: bool,
}

/// Win32 executable resource settings.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExecutableSection {
    /// Path to an `.ico` file.
    pub icon: Option<String>,
    /// Four-part version string.
    pub version: Option<String>,
    /// Company name.
    pub company: Option<String>,
    /// Product name.
    pub product: Option<String>,
    /// File description.
    pub description: Option<String>,
    /// Copyright string.
    pub copyright: Option<String>,
    /// Path to a Win32 application manifest.
    pub manifest: Option<String>,
}

/// .NET interop settings (reserved; disabled by default).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DotnetSection {
    /// Whether .NET interop is enabled.
    pub enabled: bool,
    /// Target framework such as `net8.0`.
    pub version: String,
    /// Referenced .NET assemblies.
    pub references: Vec<String>,
}

/// A declared project dependency.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dependency {
    /// Referenced project name (derived from the file stem).
    pub name: String,
    /// Relative path to the referenced `.mproj` file.
    pub path: String,
}

/// A parsed `.mproj` project manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectManifest {
    /// Package identity.
    pub package: PackageSection,
    /// Project layout and output type.
    pub project: ProjectSection,
    /// Assembly identity.
    pub assembly: AssemblySection,
    /// Build target settings.
    pub build: BuildSection,
    /// Win32 executable resources.
    pub executable: ExecutableSection,
    /// .NET interop settings.
    pub dotnet: DotnetSection,
    /// Project and package references.
    pub dependencies: Vec<Dependency>,
}

/// Errors produced while parsing an `.mproj` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManifestError {
    /// The file could not be read.
    Read(String),
    /// The XML is malformed.
    Xml(String),
    /// A scalar value is invalid.
    InvalidValue(String),
    /// A versioned package reference was declared.
    VersionDependency { name: String, version: String },
}

impl fmt::Display for ManifestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ManifestError::Read(message) => write!(f, "cannot read project file: {message}"),
            ManifestError::Xml(message) => write!(f, "invalid project XML: {message}"),
            ManifestError::InvalidValue(message) => write!(f, "invalid project value: {message}"),
            ManifestError::VersionDependency { name, version } => write!(
                f,
                "error[LUM0709]: versioned package reference `{name}` v{version} is not supported; use <ProjectReference Include=\"...\">"
            ),
        }
    }
}

impl std::error::Error for ManifestError {}

fn non_empty(value: &str) -> Option<String> {
    let trimmed = value.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn parse_bool(raw: &str) -> Result<bool, ManifestError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "true" => Ok(true),
        "false" => Ok(false),
        other => Err(ManifestError::InvalidValue(format!(
            "expected 'true' or 'false', got '{other}'"
        ))),
    }
}

fn split_list(raw: &str) -> Vec<String> {
    raw.split(|ch: char| ch == ';' || ch.is_whitespace())
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
        .collect()
}

fn attr<'a>(node: roxmltree::Node<'a, '_>, name: &str) -> Option<&'a str> {
    node.attribute(name)
        .map(str::trim)
        .filter(|text| !text.is_empty())
}

/// Parses an `.mproj` file at `path`.
pub fn parse_mproj(path: &Path) -> Result<ProjectManifest, ManifestError> {
    let text = fs::read_to_string(path).map_err(|error| ManifestError::Read(error.to_string()))?;
    parse_mproj_str(&text)
}

/// Parses `.mproj` XML text into a [`ProjectManifest`].
pub fn parse_mproj_str(text: &str) -> Result<ProjectManifest, ManifestError> {
    let doc = Document::parse(text).map_err(|error| ManifestError::Xml(error.to_string()))?;
    let root = doc.root_element();
    if root.tag_name().name() != "Project" {
        return Err(ManifestError::Xml(format!(
            "expected <Project> root, found <{}>",
            root.tag_name().name()
        )));
    }

    let mut properties: Vec<(String, String)> = Vec::new();
    let mut dependencies = Vec::new();
    let mut dotnet_references = Vec::new();

    for group in root.children().filter(|node| node.is_element()) {
        match group.tag_name().name() {
            "PropertyGroup" => {
                for element in group.children().filter(|node| node.is_element()) {
                    if let Some(text) = element.text().and_then(non_empty) {
                        properties.push((element.tag_name().name().to_owned(), text));
                    }
                }
            }
            "ItemGroup" => {
                for element in group.children().filter(|node| node.is_element()) {
                    let include = attr(element, "Include");
                    match (element.tag_name().name(), include) {
                        ("ProjectReference", Some(path)) => {
                            let name = Path::new(path)
                                .file_stem()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into_owned();
                            dependencies.push(Dependency {
                                name,
                                path: path.to_owned(),
                            });
                        }
                        ("PackageReference", Some(name)) => {
                            return Err(ManifestError::VersionDependency {
                                name: name.to_owned(),
                                version: attr(element, "Version").unwrap_or_default().to_owned(),
                            });
                        }
                        ("DotNetReference", Some(reference)) => {
                            dotnet_references.push(reference.to_owned());
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }

    let get = |key: &str| -> Option<String> {
        properties
            .iter()
            .rev()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.clone())
    };
    let get_all = |key: &str| -> Vec<String> {
        properties
            .iter()
            .filter(|(name, _)| name == key)
            .flat_map(|(_, value)| split_list(value))
            .collect()
    };

    let name = get("Name").unwrap_or_default();
    let version = get("Version").unwrap_or_else(|| "0.1.0".to_owned());
    let edition = get("Edition").unwrap_or_else(|| "2026".to_owned());
    let authors = get_all("Authors");
    let output_type = match get("OutputType").as_deref() {
        Some("Library") => OutputType::Library,
        _ => OutputType::Exe,
    };
    let sources = get_all("Sources");
    let sources = if sources.is_empty() {
        vec!["src".to_owned()]
    } else {
        sources
    };
    let assembly_name = get("AssemblyName").unwrap_or_else(|| name.clone());
    let single_file = match get("SingleFile") {
        Some(raw) => parse_bool(&raw)?,
        None => false,
    };
    let dotnet_enabled = match get("EnableDotNet") {
        Some(raw) => parse_bool(&raw)?,
        None => false,
    };

    Ok(ProjectManifest {
        package: PackageSection {
            name,
            version,
            edition,
            authors,
        },
        project: ProjectSection {
            output_type,
            sources,
        },
        assembly: AssemblySection {
            name: assembly_name,
        },
        build: BuildSection {
            target: get("Target"),
            runtime: get("Runtime"),
            single_file,
        },
        executable: ExecutableSection {
            icon: get("ExecutableIcon"),
            version: get("ExecutableVersion"),
            company: get("ExecutableCompany"),
            product: get("ExecutableProduct"),
            description: get("ExecutableDescription"),
            copyright: get("ExecutableCopyright"),
            manifest: get("ExecutableManifest"),
        },
        dotnet: DotnetSection {
            enabled: dotnet_enabled,
            version: get("TargetFramework").unwrap_or_else(|| "net8.0".to_owned()),
            references: dotnet_references,
        },
        dependencies,
    })
}

impl ProjectManifest {
    /// Converts the executable resource settings into codegen's manifest.
    ///
    /// `base` is the project directory used to resolve icon and manifest paths.
    pub fn to_executable_manifest(
        &self,
        base: &Path,
    ) -> Result<lumina_codegen::ExecutableManifest, ManifestError> {
        let version = match &self.executable.version {
            Some(raw) => lumina_codegen::parse_version(raw)
                .map_err(|error| ManifestError::InvalidValue(error.to_string()))?,
            None => [0, 0, 0, 0],
        };
        let icon_ico = match &self.executable.icon {
            Some(icon) => Some(
                fs::read(base.join(icon))
                    .map_err(|error| ManifestError::Read(error.to_string()))?,
            ),
            None => None,
        };
        let manifest_xml = match &self.executable.manifest {
            Some(manifest) => Some(
                fs::read_to_string(base.join(manifest))
                    .map_err(|error| ManifestError::Read(error.to_string()))?,
            ),
            None => None,
        };
        Ok(lumina_codegen::ExecutableManifest {
            version,
            company: self.executable.company.clone().unwrap_or_default(),
            product: self.executable.product.clone().unwrap_or_default(),
            description: self.executable.description.clone().unwrap_or_default(),
            copyright: self.executable.copyright.clone().unwrap_or_default(),
            icon_ico,
            manifest_xml,
            ..Default::default()
        })
    }

    /// Returns the assembly name, preferring `<AssemblyName>` over `<Name>`.
    pub fn assembly_name(&self) -> &str {
        &self.assembly.name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_mproj_basic() {
        let manifest = parse_mproj_str(
            r#"
<Project>
  <PropertyGroup>
    <Name>Hello</Name>
    <Version>1.0.0</Version>
    <Edition>2026</Edition>
    <Authors>Me</Authors>
    <OutputType>Exe</OutputType>
    <AssemblyName>HelloApp</AssemblyName>
    <Sources>src</Sources>
    <SingleFile>false</SingleFile>
    <Target>windows-x64</Target>
    <Runtime>self-contained</Runtime>
  </PropertyGroup>
  <PropertyGroup>
    <ExecutableVersion>1.0.0.0</ExecutableVersion>
    <ExecutableCompany>Me</ExecutableCompany>
  </PropertyGroup>
</Project>
"#,
        )
        .expect("parse");
        assert_eq!(manifest.package.name, "Hello");
        assert_eq!(manifest.package.version, "1.0.0");
        assert_eq!(manifest.package.authors, vec!["Me"]);
        assert_eq!(manifest.project.output_type, OutputType::Exe);
        assert_eq!(manifest.project.sources, vec!["src"]);
        assert_eq!(manifest.assembly.name, "HelloApp");
        assert_eq!(manifest.build.target.as_deref(), Some("windows-x64"));
        assert_eq!(manifest.build.runtime.as_deref(), Some("self-contained"));
        assert!(!manifest.build.single_file);
        assert_eq!(manifest.executable.version.as_deref(), Some("1.0.0.0"));
        assert_eq!(manifest.executable.company.as_deref(), Some("Me"));
    }

    #[test]
    fn test_parse_mproj_minimal() {
        let manifest = parse_mproj_str(
            "<Project><PropertyGroup><Name>Hello</Name><Version>1.0.0</Version></PropertyGroup></Project>",
        )
        .expect("parse");
        assert_eq!(manifest.package.name, "Hello");
        assert_eq!(manifest.project.sources, vec!["src"]);
        assert_eq!(manifest.assembly_name(), "Hello");
        assert!(!manifest.dotnet.enabled);
        assert_eq!(manifest.dotnet.version, "net8.0");
    }

    #[test]
    fn test_parse_mproj_dependencies() {
        let manifest = parse_mproj_str(
            r#"
<Project>
  <PropertyGroup><EnableDotNet>true</EnableDotNet></PropertyGroup>
  <ItemGroup>
    <ProjectReference Include="../OtherLib/OtherLib.mproj" />
  </ItemGroup>
  <ItemGroup>
    <DotNetReference Include="System.Console" />
  </ItemGroup>
</Project>
"#,
        )
        .expect("parse");
        assert!(manifest.dotnet.enabled);
        assert_eq!(manifest.dotnet.references, vec!["System.Console"]);
        assert_eq!(
            manifest.dependencies,
            vec![Dependency {
                name: "OtherLib".to_owned(),
                path: "../OtherLib/OtherLib.mproj".to_owned(),
            }]
        );
    }

    #[test]
    fn test_parse_mproj_version_dependency_error() {
        let error = parse_mproj_str(
            r#"
<Project><ItemGroup>
  <PackageReference Include="SomePkg" Version="1.0.0" />
</ItemGroup></Project>
"#,
        )
        .expect_err("versioned package should fail");
        assert!(matches!(
            error,
            ManifestError::VersionDependency { ref name, ref version }
                if name == "SomePkg" && version == "1.0.0"
        ));
        assert!(error.to_string().contains("LUM0709"));
    }
}
