use crate::common::{Fixture, area_record};
use opensoulbringer::audio::{AudioEventKind, MusicStopReason, SfxTarget};
use opensoulbringer::session::{GameSession, SessionConfig};

fn build_wav(sample_rate: u32, channels: u16, samples: &[i16]) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(b"fmt ");
    body.extend_from_slice(&16u32.to_le_bytes());
    body.extend_from_slice(&1u16.to_le_bytes());
    body.extend_from_slice(&channels.to_le_bytes());
    body.extend_from_slice(&sample_rate.to_le_bytes());
    body.extend_from_slice(&(sample_rate * u32::from(channels) * 2).to_le_bytes());
    body.extend_from_slice(&(channels * 2).to_le_bytes());
    body.extend_from_slice(&16u16.to_le_bytes());
    let mut data = Vec::with_capacity(samples.len() * 2);
    for sample in samples {
        data.extend_from_slice(&sample.to_le_bytes());
    }
    body.extend_from_slice(b"data");
    body.extend_from_slice(&(data.len() as u32).to_le_bytes());
    body.extend_from_slice(&data);
    let mut out = Vec::new();
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&((4 + body.len()) as u32).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(&body);
    out
}

fn write_wav(fixture: &Fixture, relative: &str) {
    fixture.write(relative, &build_wav(22_050, 1, &vec![0i16; 2_205]));
}

#[test]
fn session_wsfx_schedules_areas_attached_and_missing_assets() {
    let fixture = Fixture::new();
    fixture.write_text("data/flags.dat", "SFX=1\nMUSIC=1\n");
    let mut areas = area_record("outside", &[(0, 256, 250, 512)]);
    areas.extend_from_slice(&area_record("spot", &[(520, 20, 760, 240)]));
    fixture.write("levels/demo/areas.dat", &areas);
    fixture.write_text(
        "levels/demo/spos.dat",
        concat!(
            "180,280,0,10,10\r\npP_START\r\nNULL\r\n",
            "595,95,0,10,10\r\nspot_in\r\nNULL\r\n",
            "45,45,0,10,10\r\nfar\r\nNULL\r\n",
        ),
    );
    fixture.write_text(
        "data/wsfx.dat",
        concat!(
            "5\n",
            "emit.wav outside demo 10 0 50\n",
            "amb.wav outside demo 10 2 60\n",
            "spotemit.wav spot demo 10 0 75\n",
            "missing.wav outside demo 10 0 80\n",
            "rand.wav outside demo 2 1 55\n",
        ),
    );
    for name in [
        "emit.wav",
        "amb.wav",
        "spotemit.wav",
        "rand.wav",
        "attach.wav",
        "cell.wav",
    ] {
        write_wav(&fixture, &format!("data/wavs/{name}"));
    }

    let mut session =
        GameSession::new(SessionConfig::new(&fixture.root).with_seed(5)).expect("session");
    session.load_map("demo").expect("load demo");

    let snapshot = session.audio_snapshot();
    assert!(
        snapshot
            .sfx_slots
            .iter()
            .any(|slot| slot.name == "emit.wav" && !slot.looped && slot.percent == 50),
        "emitter triggers on map entry"
    );
    assert!(
        snapshot
            .sfx_slots
            .iter()
            .any(|slot| slot.name == "amb.wav" && slot.looped && slot.percent == 60),
        "ambient loop starts on area entry"
    );
    assert!(
        !snapshot
            .sfx_slots
            .iter()
            .any(|slot| slot.name == "missing.wav")
    );
    assert!(
        session
            .audio()
            .missing_tracker()
            .missing_sfx()
            .iter()
            .any(|name| name == "missing.wav")
    );

    session
        .execute_action("AttachSFXArea", &["attach.wav", "100", "spot"])
        .expect("attach area");
    session
        .execute_action("AttachSFX", &["cell.wav"])
        .expect("attach cell");
    assert_eq!(session.audio_snapshot().attached.len(), 2);

    assert!(
        session
            .place_player_at_named_point("spot_in")
            .expect("place spot_in")
    );
    let snapshot = session.audio_snapshot();
    assert!(
        snapshot
            .sfx_slots
            .iter()
            .any(|slot| slot.name == "attach.wav")
    );
    assert!(
        snapshot
            .sfx_slots
            .iter()
            .any(|slot| slot.name == "spotemit.wav")
    );
    assert!(
        !snapshot.sfx_slots.iter().any(|slot| slot.name == "amb.wav"),
        "ambient loop stops after leaving its area"
    );
    assert!(session.audio_events().iter().any(|event| matches!(
        &event.kind,
        AudioEventKind::AttachedTriggered { name, target, .. }
            if name == "attach.wav" && target == &SfxTarget::Area("spot".to_owned())
    )));

    assert!(
        session
            .place_player_at_named_point("far")
            .expect("place far")
    );
    assert!(session.audio_events().iter().any(|event| matches!(
        &event.kind,
        AudioEventKind::AttachedTriggered { name, .. } if name == "cell.wav"
    )));

    session
        .execute_action("StopSFX", &["attach.wav"])
        .expect("stop attached");
    assert!(
        session
            .audio_snapshot()
            .attached
            .iter()
            .all(|entry| entry.name != "attach.wav")
    );
    assert!(session.audio_events().iter().any(|event| matches!(
        &event.kind,
        AudioEventKind::AttachedRemoved { name } if name == "attach.wav"
    )));

    // Return to the outside area and advance enough ticks for at least one
    // random-interval trigger (freq = 2 s).
    assert!(
        session
            .place_player_at_named_point("pP_START")
            .expect("place pP_START")
    );
    for _ in 0..25 {
        session.tick();
    }
    assert!(session.audio_events().iter().any(|event| matches!(
        &event.kind,
        AudioEventKind::SfxStarted { name, .. } if name == "rand.wav"
    )));
}

#[test]
fn session_music_fade_and_dialogue_skip_forward_clean_stop_events() {
    let fixture = Fixture::new();
    fixture.write_text("data/flags.dat", "SFX=1\nMUSIC=1\n");
    write_wav(&fixture, "data/wavs/music/theme.wav");
    write_wav(&fixture, "data/wavs/music/next.wav");
    let mut session =
        GameSession::new(SessionConfig::new(&fixture.root).with_seed(7)).expect("session");
    assert_eq!(
        session.audio_mut().play_music("theme.wav"),
        opensoulbringer::audio::ActionOutcome::Done
    );
    assert_eq!(
        session.audio_mut().play_looped_music("next.wav"),
        opensoulbringer::audio::ActionOutcome::Done
    );
    for _ in 0..6 {
        session.tick();
    }
    assert!(session.audio_events().iter().any(|event| matches!(
        &event.kind,
        AudioEventKind::MusicStarted { name, looped: true, .. } if name == "next.wav"
    )));
    assert!(session.audio_events().iter().any(|event| matches!(
        &event.kind,
        AudioEventKind::MusicStopped {
            reason: MusicStopReason::Transition,
            ..
        }
    )));

    session
        .dialogue_mut()
        .say("as0001", None)
        .expect("start dialogue");
    assert!(
        session.audio_mut().say("as0001", Some(500))
            == opensoulbringer::audio::VoiceCommandOutcome::WaitForVoice
    );
    assert!(session.skip_speech());
    session.tick();
    assert!(!session.audio().is_speaking());
    assert!(session.audio_events().iter().any(|event| matches!(
        &event.kind,
        AudioEventKind::VoiceStopped {
            reason: opensoulbringer::audio::VoiceStopReason::StopCommand,
            ..
        }
    )));
}
