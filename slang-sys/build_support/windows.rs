use std::env;
use std::ffi::OsString;
use std::path::PathBuf;

struct InstalledToolchainEnvironment;

const REQUIRED_HEADERS: [&str; 5] = [
	"vcruntime.h",
	"vector",
	"corecrt.h",
	"windows.h",
	"sdkddkver.h",
];

pub fn clang_arguments(target: &str) -> Result<Vec<String>, String> {
	if !target.ends_with("-windows-msvc") || has_system_header_override(target)? {
		return Ok(Vec::new());
	}

	let inherited_paths: Vec<_> = ["INCLUDE", "EXTERNAL_INCLUDE"]
		.into_iter()
		.filter_map(read_variable)
		.flat_map(|value| env::split_paths(&value).collect::<Vec<_>>())
		.collect();
	let include_paths = if missing_headers(&inherited_paths).is_empty() {
		inherited_paths
	} else {
		let discovered_paths = discover_include_paths(target).ok_or_else(|| {
			format!(
				"No MSVC C++ toolchain with a Windows SDK was found for {target}. \
				 Install the C++ tools and Windows SDK through Visual Studio Installer, \
				 or provide explicit system header paths through BINDGEN_EXTRA_CLANG_ARGS."
			)
		})?;
		let missing = missing_headers(&discovered_paths);
		if !missing.is_empty() {
			return Err(format!(
				"The discovered toolchain for {target} is missing headers: {}. \
				 Repair the MSVC C++ tools and Windows SDK through Visual Studio Installer.",
				missing.join(", ")
			));
		}
		discovered_paths
	};

	let mut arguments = Vec::new();
	for path in include_paths {
		let path = path.into_os_string().into_string().map_err(|path| {
			format!("The Windows include path {path:?} cannot be passed to Clang as UTF-8")
		})?;
		arguments.extend(["-isystem".to_owned(), path]);
	}
	Ok(arguments)
}

fn has_system_header_override(target: &str) -> Result<bool, String> {
	let variable_names = [
		format!("BINDGEN_EXTRA_CLANG_ARGS_{target}"),
		format!("BINDGEN_EXTRA_CLANG_ARGS_{}", target.replace('-', "_")),
		"BINDGEN_EXTRA_CLANG_ARGS".to_owned(),
	];
	let Some(value) = variable_names.iter().find_map(|name| read_variable(name)) else {
		return Ok(false);
	};
	let value = value
		.to_str()
		.ok_or("BINDGEN_EXTRA_CLANG_ARGS must contain UTF-8 Clang arguments")?;
	let arguments = shlex::split(value)
		.ok_or("BINDGEN_EXTRA_CLANG_ARGS contains unmatched quotes or an incomplete escape")?;
	Ok(arguments.iter().any(|argument| {
		matches!(
			argument.as_str(),
			"-nostdinc" | "-nostdinc++" | "-nostdlibinc" | "--sysroot"
		) || [
			"--sysroot=",
			"-isysroot",
			"-isystem",
			"-imsvc",
			"/winsysroot:",
			"/vctoolsdir:",
			"/winsdkdir:",
		]
		.iter()
		.any(|prefix| argument.starts_with(prefix))
	}))
}

fn missing_headers(include_paths: &[PathBuf]) -> Vec<&'static str> {
	REQUIRED_HEADERS
		.into_iter()
		.filter(|header| !include_paths.iter().any(|path| path.join(header).is_file()))
		.collect()
}

fn discover_include_paths(target: &str) -> Option<Vec<PathBuf>> {
	let architecture = target.split('-').next()?;
	let compiler = find_msvc_tools::find_tool_with_env(
		architecture,
		"cl.exe",
		&InstalledToolchainEnvironment,
	)?;
	compiler
		.env()
		.into_iter()
		.find_map(|(name, value)| (name == "INCLUDE").then(|| env::split_paths(value).collect()))
}

fn read_variable(name: &str) -> Option<OsString> {
	println!("cargo:rerun-if-env-changed={name}");
	env::var_os(name)
}

impl find_msvc_tools::EnvGetter for InstalledToolchainEnvironment {
	fn get_env(&self, name: &'static str) -> Option<find_msvc_tools::Env> {
		// A partial developer environment makes discovery trust PATH instead of installed tools.
		if matches!(
			name,
			"VCINSTALLDIR" | "VSTEL_MSBuildProjectFullPath" | "INCLUDE" | "EXTERNAL_INCLUDE"
		) {
			return None;
		}
		read_variable(name).map(find_msvc_tools::Env::Owned)
	}
}
