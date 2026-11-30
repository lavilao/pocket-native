//! building a game on the phone, for Builder.java in a process of its own:
//! the kit's build of the game's folder alone, compiled by the LLVM the app
//! downloaded, which runs through the system's loader as Android runs no
//! program an app downloaded itself.

use std::path::Path;

use jni::objects::{JByteArray, JClass, JObject, JObjectArray, JString, JValue};
use jni::sys::{jboolean, jint, jstring};
use jni::JNIEnv;
use recomp3ds::build::Event;
use recomp3ds::phone::{self, Tier};

/// whether the phone can build: its tier, how many files at once, and why
/// not, a line each.
#[no_mangle]
extern "system" fn Java_io_github_pocketnative_Builder_judge(env: JNIEnv, _class: JClass) -> jstring {
    let read = |path: &str| std::fs::read_to_string(path).unwrap_or_default();
    let verdict = phone::judge(&read("/proc/cpuinfo"), &read("/proc/meminfo"));
    let tier = match verdict.tier {
        Tier::Blocked => "blocked",
        Tier::Warned => "warned",
        Tier::Fine => "fine",
    };
    text(env, &format!("{tier}\n{}\n{}", verdict.jobs, verdict.why))
}

fn text(env: JNIEnv, text: &str) -> jstring {
    env.new_string(text).map_or(std::ptr::null_mut(), JString::into_raw)
}

/// builds the game at paths[0], its folder going in paths[1]'s "Pocket
/// Native", with the kit's titles at paths[2], working in paths[3], with
/// the keys at paths[4] when not empty and the compiler in paths[5], the
/// shaders the game's models need listed when precache,
/// telling listener how it goes and asking it for downloads. Answers the
/// error, or null when it built.
#[no_mangle]
extern "system" fn Java_io_github_pocketnative_Builder_build<'a>(mut env: JNIEnv<'a>, _class: JClass<'a>, paths: JObjectArray<'a>, jobs: jint, precache: jboolean, listener: JObject<'a>) -> jstring {
    let outcome = (|| -> Result<(), String> {
        let mut path = |i| -> Result<String, String> {
            let item = env.get_object_array_element(&paths, i).map_err(|e| e.to_string())?;
            env.get_string(&JString::from(item)).map(String::from).map_err(|e| e.to_string())
        };
        let [rom, out, kit, work, keys, tools] = [path(0)?, path(1)?, path(2)?, path(3)?, path(4)?, path(5)?];
        let tools = Path::new(&tools);
        // a 32-bit app's process loads only 32-bit code: its games are built
        // for armv7 with the C backend, as the handheld's 32-bit builds are,
        // and run through the 32-bit system loader
        let armv7 = cfg!(target_pointer_width = "32");
        std::env::set_var("RECOMP_LOADER", if armv7 { "/system/bin/linker" } else { "/system/bin/linker64" });
        std::env::set_var("CC", tools.join("bin/clang"));
        std::env::set_var("RECOMP_LD", tools.join("bin/ld.lld"));
        // the API 29 armv7 triple, as the library itself is built: softfp
        // float arguments, which is what the engine's armeabi-v7a code takes
        std::env::set_var("RECOMP_TARGET", if armv7 { "armv7a-linux-androideabi29" } else { "aarch64-linux-gnu" });
        if !armv7 {
            std::env::set_var("RECOMP_A64", "1");
        }
        std::env::set_var("RECOMP_CFLAGS", format!("-DRECOMP_FASTMEM -ffreestanding -nostdlibinc -isystem {}", tools.join("include").display()));
        // what an armv7 build calls instead of writing out, a division above
        // all, aarch64 having one as an instruction: the NDK's compiler-rt
        if armv7 {
            let builtins = tools.join("lib/libclang_rt.builtins-arm-android.a");
            if builtins.is_file() {
                std::env::set_var("RECOMP_LIBS", &builtins);
            }
        }
        // one file at a time on a 32-bit phone: the compiler a big file takes
        // is most of its memory, and Android stops what doesn't fit
        std::env::set_var("RECOMP_JOBS", if armv7 { 1 } else { jobs.max(1) }.to_string());
        // Android has no /tmp, where clang puts an assembly file preprocessed
        let tmp = Path::new(&work).join("tmp");
        std::fs::create_dir_all(&tmp).map_err(|e| format!("{}, {e}", tmp.display()))?;
        std::env::set_var("TMPDIR", &tmp);

        let vm = env.get_java_vm().map_err(|e| e.to_string())?;
        let listener = env.new_global_ref(&listener).map_err(|e| e.to_string())?;
        // the build's threads say how it goes too, each attached for it
        let tell = |line: String| {
            if let Ok(mut env) = vm.attach_current_thread() {
                if let Ok(line) = env.new_string(line) {
                    let _ = env.call_method(listener.as_obj(), "note", "(Ljava/lang/String;)V", &[JValue::Object(&line)]);
                }
            }
        };
        let events = |event: Event| match event {
            Event::Generated { files, bytes, .. } => tell(format!("wrote {files} files, {} MiB of C", bytes >> 20)),
            Event::Note(note) => tell(note),
            Event::Compiled { done, total } => {
                if let Ok(mut env) = vm.attach_current_thread() {
                    let _ = env.call_method(listener.as_obj(), "compiled", "(II)V", &[JValue::Int(done as i32), JValue::Int(total as i32)]);
                }
            }
            Event::Built { took, .. } => tell(format!("compiled in {took:.0?}")),
            Event::Installed(_) => {}
        };
        let fetch = |url: &str| -> Result<Vec<u8>, String> {
            let mut env = vm.attach_current_thread().map_err(|e| e.to_string())?;
            let url = env.new_string(url).map_err(|e| e.to_string())?;
            let got = env.call_method(listener.as_obj(), "fetch", "(Ljava/lang/String;)[B", &[JValue::Object(&url)]).and_then(|value| value.l());
            match got {
                Ok(bytes) if !bytes.is_null() => env.convert_byte_array(JByteArray::from(bytes)).map_err(|e| e.to_string()),
                _ => {
                    let _ = env.exception_clear();
                    Err(format!("could not download {}", env.get_string(&url).map(String::from).unwrap_or_default()))
                }
            }
        };
        let keys = (!keys.is_empty()).then(|| Path::new(&keys));
        let kit = recomp3ds::kit::Kit {
            rom: Path::new(&rom),
            out: Path::new(&out),
            kit: Path::new(&kit),
            work: Path::new(&work),
            precache: precache != 0,
            keys,
            game_only: true,
            fetch: Some(&fetch),
        };
        recomp3ds::kit::run(&kit, &events)
    })();
    match outcome {
        Ok(()) => std::ptr::null_mut(),
        Err(error) => text(env, &error),
    }
}
