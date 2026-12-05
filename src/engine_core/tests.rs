use super::debug_transport::{
    DEBUG_FRAME_PERIOD_TICKS, DEBUG_TX_CAPACITY, DebugFrameQueue, DebugFrameScheduler,
};
use super::*;
#[cfg(feature = "fuel_inject")]
use crate::timing::ANGLE_MULTIPLIER;
use crate::timing::{IgnitionAction, QueueFull, WheelTiming};

#[test]
fn engine_tracks_ckps_startup_status_without_loading_parameters() {
    let mut engine = EngineCore::new();
    assert_eq!(engine.ckps_startup_status, CkpsStartupStatus::NotAttempted);
    engine.set_ckps_startup_status(CkpsStartupStatus::PolicyReady(
        CkpsStartupSourcePolicy::EepromThenFlashReserve,
    ));
    assert_eq!(
        engine.ckps_startup_policy,
        Some(CkpsStartupPolicySnapshot {
            policy: CkpsStartupSourcePolicy::EepromThenFlashReserve,
        })
    );
    assert_eq!(
        engine.ckps_startup_status,
        CkpsStartupStatus::PolicyReady(CkpsStartupSourcePolicy::EepromThenFlashReserve)
    );
    engine.set_ckps_startup_status(CkpsStartupStatus::Failed);
    assert_eq!(engine.ckps_startup_status, CkpsStartupStatus::Failed);
    assert_eq!(engine.ckps_startup_policy, None);
    assert_eq!(engine.take_ckps_startup_policy(), None);
}

#[test]
fn startup_policy_snapshot_is_single_consumer_handoff() {
    let mut engine = EngineCore::new();
    engine.set_ckps_startup_status(CkpsStartupStatus::PolicyReady(
        CkpsStartupSourcePolicy::FlashReserveOnly,
    ));

    let snapshot = engine.take_ckps_startup_policy().unwrap();
    assert_eq!(
        snapshot.validate(CkpsStartupSourcePolicy::FlashReserveOnly),
        Ok(())
    );
    assert_eq!(
        snapshot.validate(CkpsStartupSourcePolicy::EepromOnly),
        Err(CkpsStartupSourcePolicy::EepromOnly)
    );
    assert_eq!(engine.take_ckps_startup_policy(), None);
}

fn ckps_parameter_settings() -> CkpsParameterSettings {
    CkpsParameterSettings {
        wheel_teeth: 60,
        missing_teeth: 2,
        skip_teeth: 12,
        missing_threshold_factor: 640,
        ignition_cogs: 10,
        channel_count: 4,
        base_tdc_cog: 5,
        #[cfg(feature = "fuel_inject")]
        injection_timing_running_x16: [1_600, 12_800],
        #[cfg(feature = "fuel_inject")]
        injection_timing_cranking_x16: [3_200, 6_400],
        #[cfg(feature = "fuel_inject")]
        injection_angle_spec: 0x21,
        #[cfg(feature = "fuel_inject")]
        injection_config: [0x12, 0x12],
    }
}

#[cfg(feature = "fuel_inject")]
fn ckps_parameter_offsets() -> CkpsParameterOffsets {
    CkpsParameterOffsets {
        cogs_btdc: 4,
        engine_cyl: 5,
        cogs_num: 6,
        miss_num: 7,
        mttf: 8,
        ignit_cogs: 3,
        inj_timing: 10,
        inj_timing_crk: 14,
        inj_anglespec: 18,
        inj_config: 19,
    }
}

#[cfg(not(feature = "fuel_inject"))]
fn ckps_parameter_offsets() -> CkpsParameterOffsets {
    CkpsParameterOffsets {
        cogs_btdc: 4,
        engine_cyl: 5,
        cogs_num: 6,
        miss_num: 7,
        mttf: 8,
        ignit_cogs: 3,
    }
}

#[test]
fn ckps_parameter_payload_decodes_little_endian_fields() {
    let mut payload = [0u8; 21];
    payload[3] = 10;
    payload[4] = 20;
    payload[5] = 4;
    payload[6] = 60;
    payload[7] = 2;
    payload[8..10].copy_from_slice(&640u16.to_le_bytes());
    #[cfg(feature = "fuel_inject")]
    {
        payload[10..12].copy_from_slice(&1600i16.to_le_bytes());
        payload[12..14].copy_from_slice(&12800i16.to_le_bytes());
        payload[14..16].copy_from_slice(&3200i16.to_le_bytes());
        payload[16..18].copy_from_slice(&6400i16.to_le_bytes());
        payload[18] = 0x21;
        payload[19] = 0x12;
        payload[20] = 0x12;
    }

    let settings = CkpsParameterSettings::decode(&payload, ckps_parameter_offsets(), 12).unwrap();
    assert_eq!(settings.base_tdc_cog, 20);
    assert_eq!(settings.channel_count, 4);
    assert_eq!(settings.wheel_teeth, 60);
    assert_eq!(settings.missing_teeth, 2);
    assert_eq!(settings.missing_threshold_factor, 640);
    assert_eq!(settings.ignition_cogs, 10);
    assert_eq!(settings.skip_teeth, 12);
    #[cfg(feature = "fuel_inject")]
    {
        assert_eq!(settings.injection_timing_running_x16, [1600, 12800]);
        assert_eq!(settings.injection_timing_cranking_x16, [3200, 6400]);
        assert_eq!(settings.injection_angle_spec, 0x21);
        assert_eq!(settings.injection_config, [0x12, 0x12]);
    }
}

#[test]
fn ckps_parameter_payload_rejects_truncated_field() {
    let payload = [0u8; 9];
    let mut offsets = ckps_parameter_offsets();
    offsets.mttf = 8;
    assert_eq!(
        CkpsParameterSettings::decode(&payload, offsets, 12),
        Err(CkpsParameterDecodeError::OffsetOutOfRange { offset: 8, size: 2 })
    );
}

#[test]
fn ckps_parameter_load_pipeline_loads_then_decodes_payload() {
    let offsets = ckps_parameter_offsets();
    let config = CkpsParameterLoadConfig {
        record: crate::parameter_store::ParameterRecordConfig {
            offset: 1,
            payload_size: 21,
        },
        offsets,
        skip_teeth: 12,
    };
    let mut source = [0u8; 23];
    let mut record = [0u8; 23];
    #[cfg(feature = "fuel_inject")]
    {
        source[3] = 10;
        source[4] = 20;
        source[5] = 4;
        source[6] = 60;
        source[7] = 2;
        source[8..10].copy_from_slice(&640u16.to_le_bytes());
        source[10..12].copy_from_slice(&1600i16.to_le_bytes());
        source[12..14].copy_from_slice(&12800i16.to_le_bytes());
        source[14..16].copy_from_slice(&3200i16.to_le_bytes());
        source[16..18].copy_from_slice(&6400i16.to_le_bytes());
        source[18] = 0x21;
        source[19] = 0x12;
        source[20] = 0x12;
    }
    #[cfg(not(feature = "fuel_inject"))]
    {
        source[3] = 10;
        source[4] = 20;
        source[5] = 4;
        source[6] = 60;
        source[7] = 2;
        source[8..10].copy_from_slice(&640u16.to_le_bytes());
    }
    let payload_len = config.record.payload_size as usize;
    let crc = crate::parameter_store::crc16(&source[..payload_len]);
    source[payload_len..payload_len + 2].copy_from_slice(&crc.to_le_bytes());

    let settings = CkpsParameterSettings::load(config, &mut record, |address| {
        let index = usize::from(address - 1);
        Ok::<u8, u8>(source[index])
    })
    .unwrap();
    assert_eq!(settings.wheel_teeth, 60);
    assert_eq!(settings.missing_teeth, 2);
    assert_eq!(settings.missing_threshold_factor, 640);
    assert_eq!(settings.ignition_cogs, 10);
}

#[test]
fn engine_loads_ckps_parameters_only_after_successful_crc_and_validation() {
    let mut engine = EngineCore::new();
    engine.ckps.synchronized = true;
    let config = CkpsParameterLoadConfig {
        record: crate::parameter_store::ParameterRecordConfig {
            offset: 1,
            payload_size: 21,
        },
        offsets: ckps_parameter_offsets(),
        skip_teeth: 12,
    };
    let mut source = [0u8; 23];
    #[cfg(feature = "fuel_inject")]
    {
        source[3] = 10;
        source[4] = 20;
        source[5] = 4;
        source[6] = 60;
        source[7] = 2;
        source[8..10].copy_from_slice(&640u16.to_le_bytes());
        source[10..12].copy_from_slice(&1600i16.to_le_bytes());
        source[12..14].copy_from_slice(&12800i16.to_le_bytes());
        source[14..16].copy_from_slice(&3200i16.to_le_bytes());
        source[16..18].copy_from_slice(&6400i16.to_le_bytes());
        source[18] = 0x21;
        source[19] = 0x12;
        source[20] = 0x12;
    }
    #[cfg(not(feature = "fuel_inject"))]
    {
        source[3] = 10;
        source[4] = 20;
        source[5] = 4;
        source[6] = 60;
        source[7] = 2;
        source[8..10].copy_from_slice(&640u16.to_le_bytes());
    }
    let payload_len = config.record.payload_size as usize;
    let crc = crate::parameter_store::crc16(&source[..payload_len]);
    source[payload_len..payload_len + 2].copy_from_slice(&crc.to_le_bytes());
    let mut record = [0u8; 23];

    let settings = engine
        .load_ckps_parameters(config, &mut record, |address| {
            let index = usize::from(address - 1);
            Ok::<u8, u8>(source[index])
        })
        .unwrap();
    assert_eq!(settings.wheel_teeth, 60);
    assert_eq!(engine.ckps.config.wheel_teeth, 60);
    assert_eq!(engine.ckps.config.ignition_cogs, 10);
    assert!(!engine.ckps.synchronized);
}

#[test]
fn startup_flash_only_policy_does_not_read_eeprom() {
    let mut engine = EngineCore::new();
    let mut flash = [0u8; 23];
    flash[3] = 10;
    flash[4] = 20;
    flash[5] = 4;
    flash[6] = 60;
    flash[7] = 2;
    flash[8..10].copy_from_slice(&640u16.to_le_bytes());
    #[cfg(feature = "fuel_inject")]
    {
        flash[10..12].copy_from_slice(&1600i16.to_le_bytes());
        flash[12..14].copy_from_slice(&12800i16.to_le_bytes());
        flash[14..16].copy_from_slice(&3200i16.to_le_bytes());
        flash[16..18].copy_from_slice(&6400i16.to_le_bytes());
        flash[18] = 0x21;
        flash[19] = 0x12;
        flash[20] = 0x12;
    }
    let crc = crate::parameter_store::crc16(&flash[..21]);
    flash[21..23].copy_from_slice(&crc.to_le_bytes());

    let config = CkpsStartupLoadConfig {
        eeprom_record: crate::parameter_store::ParameterRecordConfig {
            offset: 1,
            payload_size: 21,
        },
        flash_record: crate::parameter_store::ParameterRecordConfig {
            offset: 100,
            payload_size: 21,
        },
        offsets: ckps_parameter_offsets(),
        skip_teeth: 12,
        source_policy: CkpsStartupSourcePolicy::FlashReserveOnly,
    };
    let mut eeprom_buffer = [0u8; 23];
    let mut flash_buffer = [0u8; 23];

    let result = engine
        .load_startup_ckps_parameters(
            config,
            &mut eeprom_buffer,
            |_| panic!("EEPROM must not be read in flash-only policy"),
            &mut flash_buffer,
            |address| Ok::<u8, u8>(flash[(address - 100) as usize]),
        )
        .unwrap();

    assert_eq!(
        result.source,
        crate::parameter_store::ParameterRecordSource::FlashReserve
    );
    assert_eq!(engine.ckps.config.wheel_teeth, 60);
}

#[test]
fn engine_rejects_bad_crc_without_replacing_ckps_state() {
    let mut engine = EngineCore::new();
    engine.ckps.synchronized = true;
    engine.ckps.cog = 42;
    let config = CkpsParameterLoadConfig {
        record: crate::parameter_store::ParameterRecordConfig {
            offset: 1,
            payload_size: 9,
        },
        offsets: ckps_parameter_offsets(),
        skip_teeth: 12,
    };
    let mut record = [0u8; 11];

    let result = engine.load_ckps_parameters(config, &mut record, |address| {
        let index = usize::from(address - 1);
        Ok::<u8, u8>(if index < 9 { b'1' } else { 0 })
    });
    assert!(matches!(
        result,
        Err(EngineCkpsLoadError::Load(CkpsParameterLoadError::Record(
            crate::parameter_store::ParameterRecordError::ChecksumMismatch { .. }
        )))
    ));
    assert!(engine.ckps.synchronized);
    assert_eq!(engine.ckps.cog, 42);
    assert_eq!(engine.ckps.config.wheel_teeth, 60);
}

#[test]
fn startup_snapshot_handoff_rejects_policy_mismatch_before_io() {
    let mut engine = EngineCore::new();
    let snapshot = CkpsStartupPolicySnapshot {
        policy: CkpsStartupSourcePolicy::FlashReserveOnly,
    };
    let config = CkpsStartupLoadConfig {
        eeprom_record: crate::parameter_store::ParameterRecordConfig {
            offset: 1,
            payload_size: 21,
        },
        flash_record: crate::parameter_store::ParameterRecordConfig {
            offset: 100,
            payload_size: 21,
        },
        offsets: ckps_parameter_offsets(),
        skip_teeth: 12,
        source_policy: CkpsStartupSourcePolicy::EepromOnly,
    };
    let mut eeprom_buffer = [0u8; 23];
    let mut flash_buffer = [0u8; 23];

    let result: Result<CkpsStartupLoadResult, CkpsStartupPolicyLoadError<()>> = engine
        .load_startup_ckps_parameters_from_snapshot(
            snapshot,
            config,
            &mut eeprom_buffer,
            |_| panic!("EEPROM callback must not run after policy mismatch"),
            &mut flash_buffer,
            |_| panic!("flash callback must not run after policy mismatch"),
        );

    assert_eq!(
        result,
        Err(CkpsStartupPolicyLoadError::PolicyMismatch {
            snapshot: CkpsStartupSourcePolicy::FlashReserveOnly,
            configured: CkpsStartupSourcePolicy::EepromOnly,
        })
    );
    assert_eq!(engine.ckps_startup_status, CkpsStartupStatus::Failed);
    assert_eq!(engine.ckps_startup_policy, None);
    assert_eq!(engine.ckps.config.wheel_teeth, 60);
}

#[test]
fn startup_snapshot_handoff_accepts_matching_eeprom_policy() {
    let mut engine = EngineCore::new();
    let snapshot = CkpsStartupPolicySnapshot {
        policy: CkpsStartupSourcePolicy::EepromOnly,
    };
    let mut eeprom = [0u8; 23];
    eeprom[3] = 10;
    eeprom[4] = 20;
    eeprom[5] = 4;
    eeprom[6] = 60;
    eeprom[7] = 2;
    eeprom[8..10].copy_from_slice(&640u16.to_le_bytes());
    #[cfg(feature = "fuel_inject")]
    {
        eeprom[10..12].copy_from_slice(&1600i16.to_le_bytes());
        eeprom[12..14].copy_from_slice(&12800i16.to_le_bytes());
        eeprom[14..16].copy_from_slice(&3200i16.to_le_bytes());
        eeprom[16..18].copy_from_slice(&6400i16.to_le_bytes());
        eeprom[18] = 0x21;
        eeprom[19] = 0x12;
        eeprom[20] = 0x12;
    }
    let crc = crate::parameter_store::crc16(&eeprom[..21]);
    eeprom[21..23].copy_from_slice(&crc.to_le_bytes());

    let config = CkpsStartupLoadConfig {
        eeprom_record: crate::parameter_store::ParameterRecordConfig {
            offset: 1,
            payload_size: 21,
        },
        flash_record: crate::parameter_store::ParameterRecordConfig {
            offset: 100,
            payload_size: 21,
        },
        offsets: ckps_parameter_offsets(),
        skip_teeth: 12,
        source_policy: CkpsStartupSourcePolicy::EepromOnly,
    };
    let mut eeprom_buffer = [0u8; 23];
    let mut flash_buffer = [0u8; 23];

    let result = engine
        .load_startup_ckps_parameters_from_snapshot(
            snapshot,
            config,
            &mut eeprom_buffer,
            |address| Ok::<u8, u8>(eeprom[usize::from(address - 1)]),
            &mut flash_buffer,
            |_| panic!("flash callback must not run in EepromOnly policy"),
        )
        .unwrap();

    assert_eq!(
        result.source,
        crate::parameter_store::ParameterRecordSource::Eeprom
    );
    assert_eq!(engine.ckps.config.wheel_teeth, 60);
    assert_eq!(
        engine.ckps_startup_status,
        CkpsStartupStatus::Applied(crate::parameter_store::ParameterRecordSource::Eeprom)
    );
}

#[test]
fn startup_load_prefers_eeprom_then_applies_ckps_parameters() {
    let mut engine = EngineCore::new();
    let mut eeprom = [0u8; 23];
    eeprom[3] = 10;
    eeprom[4] = 20;
    eeprom[5] = 4;
    eeprom[6] = 60;
    eeprom[7] = 2;
    eeprom[8..10].copy_from_slice(&640u16.to_le_bytes());
    #[cfg(feature = "fuel_inject")]
    {
        eeprom[10..12].copy_from_slice(&1600i16.to_le_bytes());
        eeprom[12..14].copy_from_slice(&12800i16.to_le_bytes());
        eeprom[14..16].copy_from_slice(&3200i16.to_le_bytes());
        eeprom[16..18].copy_from_slice(&6400i16.to_le_bytes());
        eeprom[18] = 0x21;
        eeprom[19] = 0x12;
        eeprom[20] = 0x12;
    }
    let crc = crate::parameter_store::crc16(&eeprom[..21]);
    eeprom[21..23].copy_from_slice(&crc.to_le_bytes());

    let config = CkpsStartupLoadConfig {
        eeprom_record: crate::parameter_store::ParameterRecordConfig {
            offset: 1,
            payload_size: 21,
        },
        flash_record: crate::parameter_store::ParameterRecordConfig {
            offset: 100,
            payload_size: 21,
        },
        offsets: ckps_parameter_offsets(),
        skip_teeth: 12,
        source_policy: CkpsStartupSourcePolicy::EepromThenFlashReserve,
    };
    let mut eeprom_buffer = [0u8; 23];
    let mut flash_buffer = [0u8; 23];

    let result = engine
        .load_startup_ckps_parameters(
            config,
            &mut eeprom_buffer,
            |address| Ok::<u8, u8>(eeprom[usize::from(address - 1)]),
            &mut flash_buffer,
            |_| panic!("flash reserve must not be read for valid EEPROM"),
        )
        .unwrap();

    assert_eq!(
        result.source,
        crate::parameter_store::ParameterRecordSource::Eeprom
    );
    assert_eq!(result.settings.wheel_teeth, 60);
    assert_eq!(engine.ckps.config.ignition_cogs, 10);
    assert!(!engine.ckps.synchronized);
    assert_eq!(
        engine.ckps_startup_status,
        CkpsStartupStatus::Applied(crate::parameter_store::ParameterRecordSource::Eeprom)
    );
}

#[test]
fn applying_ckps_parameters_resets_old_sync_and_clears_schedules() {
    let mut ckps = CkpsState::new(CkpsConfig::default_missing_two());
    ckps.synchronized = true;
    ckps.cog = 58;
    ckps.cog360 = 58;
    ckps.period_prev = 500;
    ckps.advance_angle = 480;
    assert!(ckps.configure_ignition_schedule(IgnitionScheduleConfig {
        tdc_cog: 12,
        channel: 0,
        channel_count: 1,
        dwell_ticks: 100,
        dead_time_ticks: 20,
    }));
    #[cfg(feature = "fuel_inject")]
    ckps.configure_injection_schedule(InjectionScheduleConfig {
        phase: 0,
        pulse_width_ticks: 100,
        pulse_reference: InjectionPulseReference::Begin,
        base_tdc_cog: 1,
        channel_count: 1,
    })
    .unwrap();

    let mut settings = ckps_parameter_settings();
    settings.wheel_teeth = 36;
    settings.missing_teeth = 1;
    ckps.apply_parameter_settings(settings).unwrap();

    assert_eq!(ckps.config.wheel_teeth, 36);
    assert_eq!(ckps.config.missing_teeth, 1);
    assert_eq!(ckps.config.skip_teeth, 12);
    assert_eq!(ckps.config.missing_threshold_factor, 640);
    assert_eq!(ckps.config.ignition_cogs, 10);
    assert!(!ckps.synchronized);
    assert_eq!(ckps.cog, 0);
    assert_eq!(ckps.cog360, 0);
    assert_eq!(ckps.period_prev, 0);
    assert_eq!(ckps.advance_angle, 0);
    assert!(ckps.ignition_schedule.is_none());
    #[cfg(feature = "fuel_inject")]
    assert!(ckps.injection_schedule.is_none());
}

#[test]
fn applying_invalid_ckps_parameters_keeps_previous_config_and_state() {
    let mut engine = EngineCore::new();
    engine.ckps.synchronized = true;
    engine.ckps.cog = 42;
    let mut settings = ckps_parameter_settings();
    settings.missing_teeth = settings.wheel_teeth;

    assert_eq!(
        engine.apply_ckps_parameters(settings),
        Err(CkpsParameterError::MissingTeethOutOfRange)
    );
    assert_eq!(engine.ckps.config.wheel_teeth, 60);
    assert_eq!(engine.ckps.config.missing_teeth, 2);
    assert!(engine.ckps.synchronized);
    assert_eq!(engine.ckps.cog, 42);
}

#[test]
fn atomic_schedule_application_configures_geometry_and_ignition() {
    let mut engine = EngineCore::new();
    engine.ckps.synchronized = true;
    let mut request = CkpsScheduleApplication {
        settings: ckps_parameter_settings(),
        dwell_ticks: 500,
        dead_time_ticks: 25,
        period_curr: 1_000,
        ignition_channel: 2,
        #[cfg(feature = "fuel_inject")]
        fuel: InjectionFuel::Petrol,
        #[cfg(feature = "fuel_inject")]
        operation: InjectionOperation::Running,
        #[cfg(feature = "fuel_inject")]
        pulse_width_ticks: 300,
    };
    request.settings.wheel_teeth = 36;
    request.settings.missing_teeth = 1;

    assert!(engine.apply_ckps_schedule(request).is_ok());
    assert_eq!(engine.ckps.config.wheel_teeth, 36);
    assert_eq!(engine.ckps.config.missing_teeth, 1);
    assert_eq!(engine.ckps.period_curr, 1_000);
    assert!(!engine.ckps.synchronized);
    assert_eq!(
        engine.ckps.ignition_schedule,
        Some(IgnitionScheduleConfig {
            tdc_cog: 41,
            channel: 2,
            channel_count: 4,
            dwell_ticks: 500,
            dead_time_ticks: 25,
        })
    );
}

#[cfg(feature = "fuel_inject")]
#[test]
fn atomic_schedule_application_rejects_invalid_injection_config_without_mutation() {
    let mut engine = EngineCore::new();
    engine.ckps.synchronized = true;
    let mut settings = ckps_parameter_settings();
    settings.injection_config[0] = 0xf2;
    let request = CkpsScheduleApplication {
        settings,
        dwell_ticks: 500,
        dead_time_ticks: 25,
        period_curr: 1_000,
        ignition_channel: 0,
        fuel: InjectionFuel::Petrol,
        operation: InjectionOperation::Running,
        pulse_width_ticks: 300,
    };

    assert_eq!(
        engine.apply_ckps_schedule(request),
        Err(CkpsScheduleApplicationError::Parameter(
            CkpsParameterError::InvalidInjectionConfigMode
        ))
    );
    assert_eq!(engine.ckps.config.wheel_teeth, 60);
    assert!(engine.ckps.synchronized);
}

fn engine_at_tooth_seven() -> EngineCore {
    let mut engine = EngineCore::new();
    engine.ckps.config.skip_teeth = 0;
    engine.ckps.icr_prev = 350;
    engine.ckps.period_prev = 1_000;
    engine.ckps.set_advance_angle(480);
    assert!(
        engine
            .ckps
            .configure_ignition_schedule(IgnitionScheduleConfig {
                tdc_cog: 12,
                channel: 0,
                channel_count: 2,
                dwell_ticks: 100,
                dead_time_ticks: 20,
            })
    );
    engine.process_ckps_capture(3_350);
    for tooth in 1..=6 {
        engine.process_ckps_capture(3_350 + tooth * 1_000);
    }
    engine
}

#[test]
fn c_parameter_settings_validate_and_map_ckps_geometry() {
    let settings = ckps_parameter_settings();
    assert_eq!(
        settings.ckps_config(),
        Ok(CkpsConfig {
            wheel_teeth: 60,
            missing_teeth: 2,
            skip_teeth: 12,
            missing_threshold_factor: 640,
            ignition_cogs: 10,
        })
    );

    let mut invalid = settings;
    invalid.missing_teeth = 60;
    assert_eq!(
        invalid.ckps_config(),
        Err(CkpsParameterError::MissingTeethOutOfRange)
    );

    invalid = settings;
    invalid.wheel_teeth = 15;
    assert_eq!(
        invalid.ckps_config(),
        Err(CkpsParameterError::UnsupportedWheelGeometry)
    );
}

#[test]
fn c_parameter_settings_distribute_ignition_tdc_by_q8_channel() {
    let settings = ckps_parameter_settings();
    let channel = settings.ignition_schedule_for_channel(2, 500, 25).unwrap();
    assert_eq!(channel.tdc_cog, 65);
    assert_eq!(channel.channel, 2);
    assert_eq!(channel.channel_count, 4);
    assert_eq!(channel.dwell_ticks, 500);
    assert_eq!(channel.dead_time_ticks, 25);

    assert_eq!(
        settings.ignition_schedule_for_channel(4, 500, 25),
        Err(CkpsParameterError::ChannelIndexOutOfRange)
    );

    let mut zero_base = settings;
    zero_base.base_tdc_cog = 0;
    assert_eq!(
        zero_base
            .ignition_schedule_for_channel(0, 500, 25)
            .unwrap()
            .tdc_cog,
        120
    );

    let mut zero_channels = settings;
    zero_channels.channel_count = 0;
    assert_eq!(
        zero_channels.ignition_schedule_for_channel(0, 500, 25),
        Err(CkpsParameterError::ChannelCountOutOfRange)
    );
}

#[cfg(feature = "fuel_inject")]
#[test]
fn c_parameter_settings_convert_injection_phase_and_reference() {
    let settings = ckps_parameter_settings();
    let petrol = settings
        .injection_schedule(InjectionFuel::Petrol, InjectionOperation::Running, 300)
        .unwrap();
    assert_eq!(petrol.phase, 3_200);
    assert_eq!(petrol.pulse_reference, InjectionPulseReference::Middle);
    assert_eq!(petrol.pulse_width_ticks, 300);
    assert_eq!(petrol.base_tdc_cog, 5);
    assert_eq!(petrol.channel_count, 4);

    let gas = settings
        .injection_schedule(InjectionFuel::Gas, InjectionOperation::Running, 300)
        .unwrap();
    assert_eq!(gas.phase, 2_560);
    assert_eq!(gas.pulse_reference, InjectionPulseReference::End);

    let cranking = settings
        .injection_schedule(InjectionFuel::Gas, InjectionOperation::Cranking, 300)
        .unwrap();
    assert_eq!(cranking.phase, 12_800);
}

#[cfg(feature = "fuel_inject")]
#[test]
fn c_parameter_settings_decode_injection_config() {
    let settings = ckps_parameter_settings();
    assert_eq!(
        settings.injection_config(InjectionFuel::Petrol).unwrap(),
        InjectionConfigSettings {
            mode: InjectionConfigMode::Simultaneous,
            squirts_per_cycle: 2,
        }
    );

    let mut invalid_mode = settings;
    invalid_mode.injection_config[0] = 0x62;
    assert_eq!(
        invalid_mode.injection_config(InjectionFuel::Petrol),
        Err(CkpsParameterError::InvalidInjectionConfigMode)
    );

    let mut invalid_squirts = settings;
    invalid_squirts.injection_config[0] = 0x15;
    assert_eq!(
        invalid_squirts.injection_config(InjectionFuel::Petrol),
        Err(CkpsParameterError::InvalidSquirtCount)
    );
}

#[cfg(feature = "fuel_inject")]
#[test]
fn c_parameter_settings_reject_invalid_injection_mode_and_phase() {
    let mut settings = ckps_parameter_settings();
    settings.injection_angle_spec = 0x03;
    assert_eq!(
        settings.injection_schedule(InjectionFuel::Petrol, InjectionOperation::Running, 100),
        Err(CkpsParameterError::InvalidInjectionAngleMode)
    );

    settings.injection_angle_spec = 0;
    settings.injection_timing_running_x16[0] = i16::MAX;
    assert_eq!(
        settings.injection_schedule(InjectionFuel::Petrol, InjectionOperation::Running, 100),
        Err(CkpsParameterError::InjectionPhaseOutOfRange)
    );
}

#[test]
fn capture_queue_preserves_order_and_reports_overflow() {
    let mut captures = CaptureQueue::<2>::new();
    captures.push(100).unwrap();
    captures.push(200).unwrap();
    assert_eq!(captures.push(300), Err(QueueFull));

    assert_eq!(captures.pop(), Some(100));
    assert_eq!(captures.pop(), Some(200));
    assert_eq!(captures.pop(), None);
}

#[test]
fn ckps_missing_tooth_sync_and_reset() {
    let mut ckps = CkpsState::new(CkpsConfig::default_missing_two());
    ckps.config.skip_teeth = 12;
    ckps.cog = 12;
    ckps.period_prev = 50;

    assert!(ckps.on_capture(400));
    assert!(ckps.synchronized);
    assert_eq!(ckps.cog360, 2);
}

#[test]
fn ckps_gap_accounts_for_both_missing_teeth() {
    let mut ckps = CkpsState::new(CkpsConfig::default_missing_two());
    ckps.config.skip_teeth = 0;
    ckps.period_prev = 100;
    assert!(ckps.on_capture(300));
    assert_eq!(ckps.cog, 2);

    let mut capture = 300;
    for _ in 0..57 {
        capture += 100;
        assert!(ckps.on_capture(capture));
    }
    assert_eq!(ckps.cog, 59);
    assert_eq!(ckps.cog360, 59);

    capture += 300;
    assert!(ckps.on_capture(capture));
    assert!(!ckps.error);
    assert_eq!(ckps.cog, 62);
    assert_eq!(ckps.cog360, 2);
}

#[test]
fn missing_tooth_recovery_schedules_against_synthetic_tooth_time() {
    let mut engine = EngineCore::new();
    engine.ckps.config.skip_teeth = 0;
    engine.ckps.period_prev = 100;
    engine.ckps.set_advance_angle(1_920);
    assert!(
        engine
            .ckps
            .configure_ignition_schedule(IgnitionScheduleConfig {
                tdc_cog: 70,
                channel: 0,
                channel_count: 2,
                dwell_ticks: 100,
                dead_time_ticks: 20,
            })
    );

    engine.process_ckps_capture(300);
    let mut capture = 300;
    for _ in 0..57 {
        capture += 100;
        engine.process_ckps_capture(capture);
    }
    assert_eq!(engine.ckps.cog, 59);

    capture += 300;
    engine.process_ckps_capture(capture);

    let dwell = engine.ignition_queue.pop().unwrap();
    let spark = engine.ignition_queue.pop().unwrap();
    assert_eq!(dwell.action, IgnitionAction::DwellStart);
    assert_eq!(dwell.deadline, 6_100 + 20);
    assert_eq!(spark.action, IgnitionAction::Spark);
    assert_eq!(spark.deadline, 6_100 + 97);
    assert_eq!(engine.ckps.current_angle, 1_536);
}

#[test]
fn engine_mode_transitions_match_main_loop_rules() {
    let mut engine = EngineCore::new();

    engine.rpm = engine.start_rpm_threshold + 1;
    engine.update_state_machine();
    assert_eq!(engine.mode, EngineMode::Idle);

    engine.throttle_open = true;
    engine.update_state_machine();
    assert_eq!(engine.mode, EngineMode::Work);

    engine.throttle_open = false;
    engine.update_state_machine();
    assert_eq!(engine.mode, EngineMode::Idle);
}

#[test]
fn engine_stop_returns_to_start_and_resets_ckps() {
    let mut engine = EngineCore::new();
    engine.mode = EngineMode::Work;
    engine.ckps.synchronized = true;
    engine
        .ignition_queue
        .push_after(100, 25, 0, IgnitionAction::Spark)
        .unwrap();

    engine.engine_stopped();

    assert_eq!(engine.mode, EngineMode::Start);
    assert_eq!(engine.cog, 0);
    assert!(!engine.ckps.synchronized);
    assert!(engine.ignition_queue.is_empty());
}

#[test]
fn bench_ckps_conditions_require_sync_and_no_faults() {
    let mut engine = EngineCore::new();
    assert!(
        !engine
            .ignition_enable_conditions(false, false)
            .output_allowed()
    );

    engine.ckps.synchronized = true;
    assert!(
        engine
            .ignition_enable_conditions(false, false)
            .output_allowed()
    );

    engine.ckps.error = true;
    assert!(
        !engine
            .ignition_enable_conditions(false, false)
            .output_allowed()
    );

    engine.ckps.error = false;
    engine.ckps.mark_schedule_failed();
    assert!(
        !engine
            .ignition_enable_conditions(false, false)
            .output_allowed()
    );

    let mut engine = EngineCore::new();
    engine.ckps.synchronized = true;
    assert!(
        !engine
            .ignition_enable_conditions(true, false)
            .output_allowed()
    );
    assert!(
        !engine
            .ignition_enable_conditions(false, true)
            .output_allowed()
    );
}

#[test]
fn bench_ckps_demo_schedule_is_valid_for_default_wheel() {
    let mut engine = EngineCore::new();
    assert!(
        engine
            .ckps
            .configure_ignition_schedule(IgnitionScheduleConfig {
                tdc_cog: 20,
                channel: 0,
                channel_count: 1,
                dwell_ticks: 937,
                dead_time_ticks: 156,
            })
    );
}

#[test]
fn snapshot_reflects_engine_state_and_faults() {
    let mut engine = EngineCore::new();
    engine.mode = EngineMode::Work;
    engine.cog = 123;
    engine.cog360 = 45;
    engine.rpm = 2_400;
    engine.ckps.synchronized = true;
    engine.ckps.advance_angle = 480;
    engine.ckps.enable_ignition(true);

    let snapshot = engine.snapshot(EngineFaults {
        capture_overflow: true,
        timed_event_overflow: false,
        stopped: false,
    });
    assert_eq!(snapshot.mode, EngineMode::Work);
    assert_eq!(snapshot.cog, 123);
    assert_eq!(snapshot.cog360, 45);
    assert_eq!(snapshot.rpm, 2_400);
    assert!(snapshot.synchronized);
    assert_eq!(snapshot.advance_angle, 480);
    assert!(snapshot.ignition_enabled);
    assert!(snapshot.capture_overflow);
    assert!(snapshot.faulted());
    assert!(!snapshot.output_allowed());

    let clean = engine.snapshot(EngineFaults::default());
    assert!(!clean.faulted());
    assert!(clean.output_allowed());

    engine.ckps.error = true;
    assert!(!engine.snapshot(EngineFaults::default()).output_allowed());
}

#[test]
fn debug_frame_round_trips_snapshot() {
    let snapshot = EngineStateSnapshot {
        mode: EngineMode::Idle,
        cog: 0x1234,
        cog360: 0x005a,
        rpm: 3_600,
        synchronized: true,
        advance_angle: -120,
        ignition_enabled: true,
        decoder_error: false,
        schedule_failed: true,
        capture_overflow: false,
        timed_event_overflow: true,
        stopped: false,
    };

    let frame = DebugFrame::encode(&snapshot);
    let bytes = frame.as_bytes();
    assert_eq!(bytes[0], DEBUG_FRAME_MAGIC);
    assert_eq!(bytes[1], DEBUG_FRAME_VERSION);
    assert_eq!(bytes.len(), DEBUG_FRAME_LEN);
    assert_eq!(DebugFrame::decode(bytes), Ok(snapshot));
}

#[test]
fn debug_frame_rejects_invalid_frames() {
    let snapshot = EngineCore::new().snapshot(EngineFaults::default());
    let frame = DebugFrame::encode(&snapshot);
    let bytes = *frame.as_bytes();

    assert_eq!(
        DebugFrame::decode(&bytes[..DEBUG_FRAME_LEN - 1]),
        Err(DebugFrameError::TooShort)
    );

    let mut bad_magic = bytes;
    bad_magic[0] ^= 0xff;
    assert_eq!(
        DebugFrame::decode(&bad_magic),
        Err(DebugFrameError::BadMagic)
    );

    let mut bad_version = bytes;
    bad_version[1] = DEBUG_FRAME_VERSION + 1;
    assert_eq!(
        DebugFrame::decode(&bad_version),
        Err(DebugFrameError::BadVersion)
    );

    let mut bad_mode = bytes;
    bad_mode[2] = 3;
    let mode_crc = crate::parameter_store::crc16(&bad_mode[..DEBUG_FRAME_LEN - 2]);
    bad_mode[DEBUG_FRAME_LEN - 2..].copy_from_slice(&mode_crc.to_le_bytes());
    assert_eq!(
        DebugFrame::decode(&bad_mode),
        Err(DebugFrameError::InvalidMode(3))
    );

    let mut unknown_flags = bytes;
    unknown_flags[3] |= 0x80;
    let flags_crc = crate::parameter_store::crc16(&unknown_flags[..DEBUG_FRAME_LEN - 2]);
    unknown_flags[DEBUG_FRAME_LEN - 2..].copy_from_slice(&flags_crc.to_le_bytes());
    assert_eq!(
        DebugFrame::decode(&unknown_flags),
        Err(DebugFrameError::UnknownFlags)
    );

    let mut corrupt = bytes;
    corrupt[4] ^= 0x01;
    assert!(matches!(
        DebugFrame::decode(&corrupt),
        Err(DebugFrameError::ChecksumMismatch { .. })
    ));
}

#[test]
fn engine_schedules_spark_and_dwell_events() {
    let mut engine = EngineCore::new();
    assert_eq!(
        engine.schedule_dwell(1_000, 192, 1_000, 100, 20, 0),
        Ok(Some(899))
    );
    assert_eq!(engine.schedule_spark(1_000, 192, 1_000, 0), Ok(Some(997)));

    assert_eq!(engine.ignition_queue.len(), 2);
    assert_eq!(
        engine.ignition_queue.pop().unwrap().action,
        IgnitionAction::DwellStart
    );
    assert_eq!(
        engine.ignition_queue.pop().unwrap().action,
        IgnitionAction::Spark
    );
}

#[test]
fn capture_planner_queues_c_derived_dwell_before_spark() {
    let mut engine = engine_at_tooth_seven();
    engine.process_ckps_capture(10_350);

    let timing = WheelTiming::new(60).unwrap();
    let dwell_delay = timing.dwell_delay(288, 1_000, 100, 20).unwrap();
    let spark_delay = timing.spark_delay(288, 1_000).unwrap();
    assert_eq!(engine.ignition_queue.len(), 2);
    let dwell = engine.ignition_queue.pop().unwrap();
    let spark = engine.ignition_queue.pop().unwrap();
    assert_eq!(dwell.action, IgnitionAction::DwellStart);
    assert_eq!(dwell.deadline, 10_350 + dwell_delay);
    assert_eq!(spark.action, IgnitionAction::Spark);
    assert_eq!(spark.deadline, 10_350 + spark_delay);
}

#[test]
fn planner_queue_overflow_latches_schedule_failure() {
    let mut engine = engine_at_tooth_seven();
    engine
        .ignition_queue
        .push_after(10_000, 10, 0, IgnitionAction::Spark)
        .unwrap();
    engine
        .ignition_queue
        .push_after(10_000, 20, 0, IgnitionAction::Spark)
        .unwrap();

    engine.process_ckps_capture(10_350);

    assert!(engine.ckps.schedule_failed());
    assert_eq!(engine.ignition_queue.len(), 3);
}

#[cfg(feature = "fuel_inject")]
#[test]
fn injection_compare_schedules_a_typed_event() {
    let mut engine = EngineCore::new();
    engine.schedule_injection_compare(1_000, 997, 2).unwrap();
    let event = engine.ignition_queue.pop().unwrap();
    assert_eq!(event.deadline, 1_997);
    assert_eq!(event.channel, 2);
    assert_eq!(event.action, IgnitionAction::InjectionStart);
}

#[cfg(feature = "fuel_inject")]
#[test]
fn injection_pulse_reference_adjusts_phase_like_c() {
    let mut ckps = CkpsState::new(CkpsConfig::default_missing_two());
    ckps.period_curr = 1_000;

    let mut schedule = InjectionScheduleConfig {
        phase: 3_200,
        pulse_width_ticks: 100,
        pulse_reference: InjectionPulseReference::Begin,
        base_tdc_cog: 1,
        channel_count: 1,
    };
    ckps.configure_injection_schedule(schedule).unwrap();
    let begin_angle = ckps.injection_angles[0];
    ckps.injection_skip_teeth[0] = 3;

    schedule.pulse_reference = InjectionPulseReference::Middle;
    ckps.configure_injection_schedule(schedule).unwrap();
    let middle_angle = ckps.injection_angles[0];
    assert_eq!(ckps.injection_skip_teeth[0], 3);

    schedule.pulse_reference = InjectionPulseReference::End;
    ckps.configure_injection_schedule(schedule).unwrap();
    let end_angle = ckps.injection_angles[0];

    assert_eq!(begin_angle, 20_032);
    assert_eq!(middle_angle, 20_023);
    assert_eq!(end_angle, 20_013);
}

#[cfg(feature = "fuel_inject")]
#[test]
fn injection_planner_queues_compb_event_in_two_tooth_window() {
    let mut engine = EngineCore::new();
    engine.ckps.config.skip_teeth = 0;
    engine.ckps.period_prev = 1_000;
    assert_eq!(
        engine
            .ckps
            .configure_injection_schedule(InjectionScheduleConfig {
                phase: (720 * ANGLE_MULTIPLIER - 96) as i16,
                pulse_width_ticks: 500,
                pulse_reference: InjectionPulseReference::Begin,
                base_tdc_cog: 60,
                channel_count: 1,
            }),
        Ok(())
    );

    engine.process_ckps_capture(3_000);
    let mut capture = 3_000;
    for _ in 0..58 {
        capture += 1_000;
        engine.process_ckps_capture(capture);
    }

    let event = engine.ignition_queue.pop().unwrap();
    let timing = WheelTiming::new(60).unwrap();
    let delay = timing.injection_delay(288, 1_000).unwrap();
    assert_eq!(event.deadline, capture + delay);
    assert_eq!(event.channel, 0);
    assert_eq!(event.action, IgnitionAction::InjectionStart);
    assert!(engine.ignition_queue.is_empty());
}

#[cfg(feature = "fuel_inject")]
#[test]
fn injection_event_uses_recovered_tooth_timestamp() {
    let mut engine = EngineCore::new();
    engine.ckps.config.skip_teeth = 0;
    engine.ckps.period_prev = 100;
    engine
        .ckps
        .configure_injection_schedule(InjectionScheduleConfig {
            phase: (720 * ANGLE_MULTIPLIER - 96) as i16,
            pulse_width_ticks: 50,
            pulse_reference: InjectionPulseReference::Begin,
            base_tdc_cog: 60,
            channel_count: 1,
        })
        .unwrap();

    engine.process_ckps_capture(300);
    let mut capture = 300;
    for _ in 0..57 {
        capture += 100;
        engine.process_ckps_capture(capture);
    }
    assert_eq!(engine.ckps.cog, 59);

    capture += 300;
    engine.process_ckps_capture(capture);

    let event = engine.ignition_queue.pop().unwrap();
    let delay = WheelTiming::new(60)
        .unwrap()
        .injection_delay(288, 100)
        .unwrap();
    assert_eq!(event.deadline, (capture - 200) + delay);
    assert_eq!(event.action, IgnitionAction::InjectionStart);
}

#[cfg(feature = "fuel_inject")]
#[test]
fn injection_channels_follow_q8_tooth_spacing() {
    let mut ckps = CkpsState::new(CkpsConfig::default_missing_two());
    ckps.configure_injection_schedule(InjectionScheduleConfig {
        phase: 0,
        pulse_width_ticks: 0,
        pulse_reference: InjectionPulseReference::Begin,
        base_tdc_cog: 1,
        channel_count: 3,
    })
    .unwrap();

    assert_eq!(&ckps.injection_angles[..3], &[192, 7_872, 15_552]);
}

#[cfg(feature = "fuel_inject")]
#[test]
fn injection_midpoint_requires_a_measured_period() {
    let mut ckps = CkpsState::new(CkpsConfig::default_missing_two());
    assert_eq!(
        ckps.configure_injection_schedule(InjectionScheduleConfig {
            phase: 1_000,
            pulse_width_ticks: 100,
            pulse_reference: InjectionPulseReference::Middle,
            base_tdc_cog: 1,
            channel_count: 1,
        }),
        Err(InjectionScheduleError::PeriodUnavailable)
    );
}

#[test]
fn town_v49_profile_decodes_real_60_2_dump() {
    const RECORD: &[u8] = include_bytes!("testdata/town_003_params.bin");
    let mut record = [0u8; 578];
    let settings = CkpsLegacyParameterProfile::TOWN_V49
        .load(&mut record, |address| {
            Ok::<u8, ()>(RECORD[usize::from(address)])
        })
        .expect("CRC и поля реального дампа Town_003 должны декодироваться");

    assert_eq!(settings.wheel_teeth, 60);
    assert_eq!(settings.missing_teeth, 2);
    assert_eq!(settings.channel_count, 4);
    assert_eq!(settings.base_tdc_cog, 20);
    assert_eq!(settings.ignition_cogs, 10);
    assert_eq!(settings.skip_teeth, 5);
    assert_eq!(settings.missing_threshold_factor, 640);
    #[cfg(feature = "fuel_inject")]
    {
        assert_eq!(settings.injection_timing_running_x16, [0, 0]);
        assert_eq!(settings.injection_timing_cranking_x16, [0, 0]);
        assert_eq!(settings.injection_angle_spec, 0);
        assert_eq!(settings.injection_config, [0x12, 0x12]);
    }

    let config = settings.ckps_config().unwrap();
    assert_eq!(config.wheel_teeth, 60);
    assert_eq!(config.missing_teeth, 2);
    assert_eq!(config.skip_teeth, 5);
    assert_eq!(config.missing_threshold_factor, 640);
    assert_eq!(config.ignition_cogs, 10);
}

#[test]
fn town_v49_profile_decodes_real_distributor_dump_and_rejects_it_as_ckps() {
    const RECORD: &[u8] = include_bytes!("testdata/town_0060_params.bin");
    let mut record = [0u8; 578];
    let settings = CkpsLegacyParameterProfile::TOWN_V49
        .load(&mut record, |address| {
            Ok::<u8, ()>(RECORD[usize::from(address)])
        })
        .expect("CRC и поля реального дампа Town_0060 должны декодироваться");

    assert_eq!(settings.wheel_teeth, 4);
    assert_eq!(settings.missing_teeth, 0);
    assert_eq!(settings.channel_count, 4);
    assert_eq!(settings.base_tdc_cog, 1);
    assert_eq!(settings.ignition_cogs, 10);
    assert_eq!(
        settings.ckps_config(),
        Err(CkpsParameterError::UnsupportedWheelGeometry)
    );
}

#[test]
fn town_v49_profile_rejects_corrupted_dump_crc() {
    const RECORD: &[u8] = include_bytes!("testdata/town_003_params.bin");
    let mut record = [0u8; 578];
    let result = CkpsLegacyParameterProfile::TOWN_V49.load(&mut record, |address| {
        let mut byte = RECORD[usize::from(address)];
        if address == 1 {
            byte ^= 0xff;
        }
        Ok::<u8, ()>(byte)
    });

    assert!(matches!(
        result,
        Err(CkpsParameterLoadError::Record(
            crate::parameter_store::ParameterRecordError::ChecksumMismatch { .. }
        ))
    ));
}

fn sample_debug_frame(seed: u8) -> [u8; DEBUG_FRAME_LEN] {
    let mut frame = [0u8; DEBUG_FRAME_LEN];
    for (index, byte) in frame.iter_mut().enumerate() {
        *byte = seed.wrapping_add(index as u8);
    }
    frame
}

#[test]
fn debug_frame_queue_preserves_frame_order() {
    let first = sample_debug_frame(0x10);
    let second = sample_debug_frame(0x40);
    let mut queue = DebugFrameQueue::<DEBUG_TX_CAPACITY>::new();

    assert!(queue.push_frame(&first));
    assert!(queue.push_frame(&second));

    let mut received = [0u8; DEBUG_FRAME_LEN];
    for byte in &mut received {
        *byte = queue.pop().expect("первый кадр должен быть в очереди");
    }
    assert_eq!(received, first);

    for byte in &mut received {
        *byte = queue.pop().expect("второй кадр должен быть в очереди");
    }
    assert_eq!(received, second);
    assert_eq!(queue.pop(), None);
}

#[test]
fn debug_frame_queue_never_stores_partial_frame() {
    let frame = sample_debug_frame(0);
    let overflow = [0xaa; DEBUG_FRAME_LEN];
    let mut queue = DebugFrameQueue::<DEBUG_TX_CAPACITY>::new();

    for _ in 0..3 {
        assert!(queue.push_frame(&frame));
    }
    assert_eq!(queue.free_room(), 4);
    assert!(!queue.push_frame(&overflow));

    let mut received = [0u8; DEBUG_FRAME_LEN];
    for byte in &mut received {
        *byte = queue.pop().expect("первый кадр не должен быть потерян");
    }
    assert_eq!(received, frame);
    assert_eq!(queue.free_room(), 24);
    assert!(queue.push_frame(&overflow));
}

#[test]
fn debug_frame_scheduler_respects_period_and_wraparound() {
    let mut scheduler = DebugFrameScheduler::new();
    scheduler.start(100);
    assert!(!scheduler.due(100 + DEBUG_FRAME_PERIOD_TICKS - 1));
    assert!(scheduler.due(100 + DEBUG_FRAME_PERIOD_TICKS));
    assert!(!scheduler.due(100 + DEBUG_FRAME_PERIOD_TICKS));
    assert!(scheduler.due(100 + 2 * DEBUG_FRAME_PERIOD_TICKS));

    let mut wrapped = DebugFrameScheduler::new();
    wrapped.start(65_530);
    assert!(!wrapped.due(65_535));
    assert!(wrapped.due(4));
}

#[test]
fn debug_frame_queue_delivers_decodable_frame() {
    let snapshot = EngineCore::new().snapshot(EngineFaults {
        capture_overflow: true,
        timed_event_overflow: false,
        stopped: true,
    });
    let frame = DebugFrame::encode(&snapshot);
    let mut queue = DebugFrameQueue::<DEBUG_TX_CAPACITY>::new();
    assert!(queue.push_frame(frame.as_bytes()));

    let mut bytes = [0u8; DEBUG_FRAME_LEN];
    for byte in &mut bytes {
        *byte = queue.pop().expect("кадр должен полностью пройти очередь");
    }

    assert_eq!(DebugFrame::decode(&bytes), Ok(snapshot));
}
