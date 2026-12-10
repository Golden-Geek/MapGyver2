use super::*;
use std::time::{Duration, Instant};

const CODE: &str = "void main() { fragColor = vec4(1.0); }";

fn source(revision: usize) -> ProgramSource {
    ProgramSource {
        format: FragmentFormat::Glsl,
        code: format!("// revision {revision}\n{CODE}").into(),
        file: false,
    }
}

#[test]
fn recent_programs_are_bounded_and_keyed_by_the_exact_revision() {
    let mut recent = RecentPrograms::default();
    for revision in 0..RECENT_PROGRAMS {
        let source = source(revision);
        let program = FragmentEffect::compile(source.format, &source.code).unwrap();
        recent.store(source, FragmentFormat::Glsl, program);
    }

    let first = source(0);
    let (format, program) = recent.take(&first).unwrap();
    recent.store(first, format, program);
    let newest = source(RECENT_PROGRAMS);
    let program = FragmentEffect::compile(newest.format, &newest.code).unwrap();
    recent.store(newest, FragmentFormat::Glsl, program);

    assert_eq!(recent.0.len(), RECENT_PROGRAMS);
    assert!(recent.take(&source(1)).is_none(), "evict the least recent program");
    let mut first = source(0);
    first.format = FragmentFormat::Isf;
    assert!(recent.take(&first).is_none());
    first.format = FragmentFormat::Glsl;
    first.file = true;
    assert!(recent.take(&first).is_none());
    assert!(recent.take(&source(0)).is_some());
}

#[test]
fn compile_finishes_off_selection_and_reselection_reuses_only_unchanged_source() {
    let dir = tempfile::tempdir().unwrap();
    let mut shaders = Shaders::new(dir.path(), WorkerNotifier::new(|| {})).unwrap();
    let shader = source(0);
    let input = ShaderInput::Embedded {
        code: shader.code.clone(),
    };

    shaders.sync_programs(HashMap::from([(shader.clone(), &input)]));
    // The compile can run immediately, but its result only publishes when the owner drains it.
    assert!(matches!(
        shaders.program(shader.format, &input),
        Ok(Program::Pending(ShaderPending::Compiling))
    ));
    assert!(shaders.running);
    shaders.sync_programs(HashMap::new());
    let deadline = Instant::now() + Duration::from_secs(5);
    while shaders.running {
        assert!(Instant::now() < deadline, "shader did not compile");
        std::thread::sleep(Duration::from_millis(5));
        shaders.service().unwrap();
    }

    assert!(matches!(shaders.program(shader.format, &input), Ok(Program::Idle)));
    shaders.sync_programs(HashMap::from([(shader.clone(), &input)]));
    assert!(matches!(shaders.program(shader.format, &input), Ok(Program::Ready(_))));
    assert!(!shaders.running, "reselection should not send work to the compiler");

    let edited = ShaderInput::Embedded { code: source(1).code };
    shaders.sync_programs(HashMap::from([(source(1), &edited)]));
    assert!(matches!(
        shaders.program(shader.format, &edited),
        Ok(Program::Pending(ShaderPending::Compiling))
    ));
    assert!(shaders.running, "edited content must go through the compiler");
}
