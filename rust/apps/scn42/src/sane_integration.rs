use super::{new_scn, Scn, PICK_SCAN_SOURCE, SCAN_SOURCE};
use std::{
    env, fs,
    process::Command,
    thread,
    time::{Duration, Instant},
};
use suite42_app::App;

#[test]
#[ignore = "requires scanimage and the SANE test backend"]
fn source_picker_scans_feeder_then_flatbed() {
    const FIXTURE: &str = "OFF42_SANE_TEST_DIR";
    let Some(dir) = env::var_os(FIXTURE).map(std::path::PathBuf::from) else {
        // Give only this test process a virtual scanner and private application preferences.
        let fixture = tempfile::tempdir().unwrap();
        let dir = fixture.path();
        fs::write(dir.join("dll.conf"), "test\n").unwrap();
        fs::write(
            dir.join("test.conf"),
            "number_of_devices 1\nresolution 50.0\nbr_x 16.0\nbr_y 20.0\n",
        )
        .unwrap();
        let status = Command::new(env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "sane_integration::source_picker_scans_feeder_then_flatbed",
            ])
            .env(FIXTURE, dir)
            .env("SANE_CONFIG_DIR", dir)
            .env("XDG_DATA_HOME", dir.join("data"))
            .status()
            .unwrap();
        assert!(status.success());
        return;
    };
    assert_eq!(
        env::var_os("SANE_CONFIG_DIR").as_deref(),
        Some(dir.as_os_str())
    );
    assert_eq!(
        env::var_os("XDG_DATA_HOME").as_deref(),
        Some(dir.join("data").as_os_str())
    );
    assert_eq!(fs::read_to_string(dir.join("dll.conf")).unwrap(), "test\n");

    fn wait_for(app: &mut Scn, ready: impl Fn(&Scn) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(30);
        while !ready(app) {
            app.poll_background();
            assert!(Instant::now() < deadline, "{}", app.status());
            thread::sleep(Duration::from_millis(20));
        }
    }
    fn choose(app: &mut Scn, source: &str) {
        wait_for(app, |app| !app.scanner.discovering());
        assert_eq!(
            app.take_pending_command(),
            Some(PICK_SCAN_SOURCE),
            "{}",
            app.status()
        );
        let choices = app.input_choices(PICK_SCAN_SOURCE);
        let label = choices[0]
            .1
            .iter()
            .find(|name| name.ends_with(source))
            .unwrap();
        app.input_action(PICK_SCAN_SOURCE, std::slice::from_ref(label))
            .unwrap();
        assert!(app.status().contains(source));
    }

    let mut app = new_scn();
    app.action(19).unwrap(); // From Scanner opens the source picker on first use.
    choose(&mut app, "Automatic Document Feeder");
    wait_for(&mut app, |app| app.scan.is_none());
    // The SANE test device runs out of paper after ten sheets.
    assert_eq!(app.items().len(), 10, "{}", app.status());
    assert!(app
        .doc
        .pages()
        .iter()
        .all(|page| page.dpi_x == 50 && page.dpi_y == 50));
    assert!(new_scn().status().contains("Automatic Document Feeder"));

    app.action(SCAN_SOURCE).unwrap();
    choose(&mut app, "Flatbed");
    assert_eq!(app.items().len(), 10);
    app.action(19).unwrap();
    wait_for(&mut app, |app| app.scan.is_none());
    assert_eq!(app.items().len(), 11, "{}", app.status());
}
