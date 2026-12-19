use belf_sdk::{DerivedNames, ModuleId};

#[test]
fn accepts_canonical_immutable_module_ids() {
    for value in ["calendar", "employee-monitoring", "a1", "module-2"] {
        let id = ModuleId::parse(value).expect("canonical module ID");
        assert_eq!(id.as_str(), value);
    }
}

#[test]
fn rejects_ids_that_cannot_be_safe_naming_roots() {
    for value in [
        "",
        "Calendar",
        "calendar_module",
        "-calendar",
        "calendar-",
        "calendar--sync",
        "../calendar",
        "calendar/../../core",
        "календарь",
    ] {
        assert!(
            ModuleId::parse(value).is_err(),
            "accepted unsafe ID: {value}"
        );
    }
}

#[test]
fn derives_every_calendar_namespace_from_the_module_id() {
    let names = DerivedNames::from(&ModuleId::parse("calendar").unwrap());

    assert_eq!(names.directory, "calendar");
    assert_eq!(names.sql_prefix, "calendar_");
    assert_eq!(names.api_base, "/api/modules/calendar");
    assert_eq!(names.permission_prefix, "calendar.");
    assert_eq!(names.event_prefix, "calendar.");
    assert_eq!(names.error_prefix, "CALENDAR_");
    assert_eq!(names.storage_prefix, "modules/calendar/");
    assert_eq!(names.css_prefix, "belf-module-calendar-");
    assert_eq!(names.translation_prefix, "modules.calendar.");
    assert_eq!(names.registry_key, "calendar");
}

#[test]
fn converts_hyphens_only_for_namespaces_that_require_it() {
    let names = DerivedNames::from(&ModuleId::parse("employee-monitoring").unwrap());

    assert_eq!(names.sql_prefix, "employee_monitoring_");
    assert_eq!(names.error_prefix, "EMPLOYEE_MONITORING_");
    assert_eq!(names.api_base, "/api/modules/employee-monitoring");
    assert_eq!(names.permission_prefix, "employee-monitoring.");
}
