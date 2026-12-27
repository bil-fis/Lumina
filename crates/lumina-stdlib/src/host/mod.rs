//! Native implementations of the built-in methods.

mod collections;
mod compare;
mod console;
mod datetime;
mod environment;
mod exception;
mod gc;
mod io;
mod json;
mod math;
mod random;
mod string;
mod text;
mod threading;
mod time;
#[path = "type.rs"]
mod type_;

use lumina_runtime::HostFn;

/// Single source of truth for host functions: `(name, function)` in `host_fn_idx` order.
///
/// The name is the identifier used by `@host("...")` in standard-library `.lu`
/// declarations; the position in this table is the `host_fn_idx` stored in LIR.
/// Order is part of the serialized format: append, never reorder.
static HOST_FN_TABLE: &[(&str, HostFn)] = &[
    // String
    ("string_length", string::host_string_length as HostFn),
    ("string_concat", string::host_string_concat as HostFn),
    ("string_toupper", string::host_string_toupper as HostFn),
    ("string_tolower", string::host_string_tolower as HostFn),
    ("string_substring", string::host_string_substring as HostFn),
    // Console
    (
        "console_writeline_string",
        console::host_console_writeline_string as HostFn,
    ),
    (
        "console_writeline_int",
        console::host_console_writeline_int as HostFn,
    ),
    (
        "console_writeline_empty",
        console::host_console_writeline_empty as HostFn,
    ),
    (
        "console_write_string",
        console::host_console_write_string as HostFn,
    ),
    (
        "console_write_int",
        console::host_console_write_int as HostFn,
    ),
    ("console_readline", console::host_console_readline as HostFn),
    // Math
    ("math_sqrt", math::host_math_sqrt as HostFn),
    ("math_abs_double", math::host_math_abs_double as HostFn),
    ("math_abs_int", math::host_math_abs_int as HostFn),
    // List
    ("list_init", collections::host_list_init as HostFn),
    ("list_add", collections::host_list_add as HostFn),
    ("list_get", collections::host_list_get as HostFn),
    ("list_set", collections::host_list_set as HostFn),
    ("list_count", collections::host_list_count as HostFn),
    ("list_clear", collections::host_list_clear as HostFn),
    ("list_index_of", collections::host_list_index_of as HostFn),
    ("list_contains", collections::host_list_contains as HostFn),
    ("list_remove", collections::host_list_remove as HostFn),
    ("list_remove_at", collections::host_list_remove_at as HostFn),
    ("list_insert", collections::host_list_insert as HostFn),
    // Map
    ("map_init", collections::host_map_init as HostFn),
    ("map_get", collections::host_map_get as HostFn),
    ("map_set", collections::host_map_set as HostFn),
    (
        "map_contains_key",
        collections::host_map_contains_key as HostFn,
    ),
    ("map_remove", collections::host_map_remove as HostFn),
    ("map_count", collections::host_map_count as HostFn),
    ("map_clear", collections::host_map_clear as HostFn),
    ("map_keys", collections::host_map_keys as HostFn),
    ("map_values", collections::host_map_values as HostFn),
    // Set
    ("set_init", collections::host_set_init as HostFn),
    ("set_add", collections::host_set_add as HostFn),
    ("set_contains", collections::host_set_contains as HostFn),
    ("set_remove", collections::host_set_remove as HostFn),
    ("set_count", collections::host_set_count as HostFn),
    ("set_clear", collections::host_set_clear as HostFn),
    // Queue
    ("queue_init", collections::host_queue_init as HostFn),
    ("queue_enqueue", collections::host_queue_enqueue as HostFn),
    ("queue_dequeue", collections::host_queue_dequeue as HostFn),
    ("queue_peek", collections::host_queue_peek as HostFn),
    ("queue_count", collections::host_queue_count as HostFn),
    ("queue_is_empty", collections::host_queue_is_empty as HostFn),
    // Stack
    ("stack_init", collections::host_stack_init as HostFn),
    ("stack_push", collections::host_stack_push as HostFn),
    ("stack_pop", collections::host_stack_pop as HostFn),
    ("stack_peek", collections::host_stack_peek as HostFn),
    ("stack_count", collections::host_stack_count as HostFn),
    ("stack_is_empty", collections::host_stack_is_empty as HostFn),
    // Console Object overload
    (
        "console_writeline_object",
        console::host_console_writeline_object as HostFn,
    ),
    // DateTime
    ("datetime_now", datetime::host_datetime_now as HostFn),
    ("datetime_utcnow", datetime::host_datetime_utcnow as HostFn),
    (
        "datetime_to_string",
        datetime::host_datetime_to_string as HostFn,
    ),
    ("datetime_sub", datetime::host_datetime_sub as HostFn),
    // TimeSpan
    (
        "timespan_total_seconds",
        datetime::host_timespan_total_seconds as HostFn,
    ),
    (
        "timespan_total_milliseconds",
        datetime::host_timespan_total_milliseconds as HostFn,
    ),
    (
        "timespan_total_minutes",
        datetime::host_timespan_total_minutes as HostFn,
    ),
    (
        "timespan_to_string",
        datetime::host_timespan_to_string as HostFn,
    ),
    // Text
    ("text_upper", text::host_text_upper as HostFn),
    ("text_lower", text::host_text_lower as HostFn),
    ("text_trim", text::host_text_trim as HostFn),
    ("text_split", text::host_text_split as HostFn),
    ("text_join", text::host_text_join as HostFn),
    ("text_replace", text::host_text_replace as HostFn),
    ("text_contains", text::host_text_contains as HostFn),
    ("text_starts_with", text::host_text_starts_with as HostFn),
    ("text_ends_with", text::host_text_ends_with as HostFn),
    ("text_substring", text::host_text_substring as HostFn),
    ("text_format", text::host_text_format as HostFn),
    ("text_is_empty", text::host_text_is_empty as HostFn),
    (
        "text_is_whitespace",
        text::host_text_is_whitespace as HostFn,
    ),
    // IO.File
    ("file_read_all_text", io::host_file_read_all_text as HostFn),
    (
        "file_write_all_text",
        io::host_file_write_all_text as HostFn,
    ),
    ("file_exists", io::host_file_exists as HostFn),
    ("file_delete", io::host_file_delete as HostFn),
    ("file_copy", io::host_file_copy as HostFn),
    ("file_move", io::host_file_move as HostFn),
    // IO.Dir
    ("dir_create", io::host_dir_create as HostFn),
    ("dir_delete", io::host_dir_delete as HostFn),
    ("dir_exists", io::host_dir_exists as HostFn),
    ("dir_list", io::host_dir_list as HostFn),
    ("dir_current", io::host_dir_current as HostFn),
    // IO.Path
    ("path_join", io::host_path_join as HostFn),
    ("path_get_ext", io::host_path_get_ext as HostFn),
    ("path_get_file_name", io::host_path_get_file_name as HostFn),
    ("path_get_dir", io::host_path_get_dir as HostFn),
    // Time
    ("time_now", time::host_time_now as HostFn),
    ("time_utcnow", time::host_time_utcnow as HostFn),
    ("time_sleep", time::host_time_sleep as HostFn),
    // Stopwatch
    (
        "stopwatch_start_new",
        time::host_stopwatch_start_new as HostFn,
    ),
    ("stopwatch_stop", time::host_stopwatch_stop as HostFn),
    ("stopwatch_elapsed", time::host_stopwatch_elapsed as HostFn),
    ("stopwatch_reset", time::host_stopwatch_reset as HostFn),
    // Math float overload (appended to preserve existing indices)
    ("math_sqrt_float", math::host_math_sqrt_float as HostFn),
    // Environment
    (
        "environment_args",
        environment::host_environment_args as HostFn,
    ),
    (
        "environment_exit",
        environment::host_environment_exit as HostFn,
    ),
    (
        "environment_get_env",
        environment::host_environment_get_env as HostFn,
    ),
    (
        "environment_set_env",
        environment::host_environment_set_env as HostFn,
    ),
    (
        "environment_current_dir",
        environment::host_environment_current_dir as HostFn,
    ),
    (
        "environment_is_windows",
        environment::host_environment_is_windows as HostFn,
    ),
    (
        "environment_is_linux",
        environment::host_environment_is_linux as HostFn,
    ),
    (
        "environment_is_mac",
        environment::host_environment_is_mac as HostFn,
    ),
    (
        "environment_platform_name",
        environment::host_environment_platform_name as HostFn,
    ),
    // Text.SplitLines (appended to preserve existing indices)
    ("text_split_lines", text::host_text_split_lines as HostFn),
    // System.Type
    ("type_name", type_::host_type_name as HostFn),
    ("type_full_name", type_::host_type_full_name as HostFn),
    (
        "type_is_instance_of",
        type_::host_type_is_instance_of as HostFn,
    ),
    // Text.ParseInt / ParseFloat
    ("text_parse_int", type_::host_text_parse_int as HostFn),
    ("text_parse_float", type_::host_text_parse_float as HostFn),
    // Object.GetType
    ("object_get_type", type_::host_object_get_type as HostFn),
    // Console.ReadKey (line-buffered key press)
    ("console_readkey", console::host_console_readkey as HostFn),
    // Random.Next(min, max)
    ("random_next", random::host_random_next as HostFn),
    // Json
    ("json_parse", json::host_json_parse as HostFn),
    ("json_serialize", json::host_json_serialize as HostFn),
    ("json_get_string", json::host_json_get_string as HostFn),
    ("json_get_int", json::host_json_get_int as HostFn),
    ("json_get_double", json::host_json_get_double as HostFn),
    ("json_get_bool", json::host_json_get_bool as HostFn),
    ("json_get", json::host_json_get as HostFn),
    ("json_get_array", json::host_json_get_array as HostFn),
    ("json_set", json::host_json_set as HostFn),
    ("json_type_of", json::host_json_type_of as HostFn),
    // Exception types
    (
        "exception_init_default",
        exception::host_exception_init_default as HostFn,
    ),
    (
        "exception_init_string",
        exception::host_exception_init_string as HostFn,
    ),
    (
        "exception_get_message",
        exception::host_exception_get_message as HostFn,
    ),
    // Primitive CompareTo
    ("int32_compareto", compare::host_int32_compareto as HostFn),
    ("int64_compareto", compare::host_int64_compareto as HostFn),
    (
        "float32_compareto",
        compare::host_float32_compareto as HostFn,
    ),
    (
        "float64_compareto",
        compare::host_float64_compareto as HostFn,
    ),
    ("bool_compareto", compare::host_bool_compareto as HostFn),
    ("char_compareto", compare::host_char_compareto as HostFn),
    ("string_compareto", compare::host_string_compareto as HostFn),
    // Threading
    ("thread_start", threading::host_thread_start as HostFn),
    ("thread_join", threading::host_thread_join as HostFn),
    ("thread_sleep", threading::host_thread_sleep as HostFn),
    (
        "thread_current_id",
        threading::host_thread_current_id as HostFn,
    ),
    // GC
    ("gc_collect", gc::host_gc_collect as HostFn),
    (
        "gc_collection_count",
        gc::host_gc_collection_count as HostFn,
    ),
];

/// Returns the host function table: `(name, function)` in `host_fn_idx` order.
pub fn host_fn_table() -> &'static [(&'static str, HostFn)] {
    HOST_FN_TABLE
}

/// Returns every host function in `host_fn_idx` order.
pub fn host_fns() -> Vec<HostFn> {
    host_fn_table()
        .iter()
        .map(|(_, function)| *function)
        .collect()
}

/// Resolves a `@host("...")` name to its `host_fn_idx`.
pub fn host_fn_by_name(name: &str) -> Option<u32> {
    host_fn_table()
        .iter()
        .position(|(candidate, _)| *candidate == name)
        .map(|index| index as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_host_fn_table_length() {
        assert_eq!(host_fn_table().len(), 141);
    }

    #[test]
    fn test_host_fns_matches_table() {
        assert_eq!(host_fns().len(), host_fn_table().len());
    }

    #[test]
    fn test_host_fn_by_name_string_length() {
        assert_eq!(host_fn_by_name("string_length"), Some(0));
    }

    #[test]
    fn test_host_fn_by_name_unknown() {
        assert_eq!(host_fn_by_name("nonexistent"), None);
    }

    #[test]
    fn test_host_fn_table_names_unique() {
        let table = host_fn_table();
        for (index, (name, _)) in table.iter().enumerate() {
            assert!(
                !table[..index].iter().any(|(other, _)| other == name),
                "duplicate host function name `{name}`"
            );
        }
    }

    #[test]
    fn test_host_fn_name_indexes() {
        assert_eq!(host_fn_by_name("string_substring"), Some(4));
        assert_eq!(host_fn_by_name("console_writeline_string"), Some(5));
        assert_eq!(host_fn_by_name("list_add"), Some(15));
        assert_eq!(host_fn_by_name("json_parse"), Some(115));
        assert_eq!(host_fn_by_name("math_abs_int"), Some(13));
        assert_eq!(host_fn_by_name("string_compareto"), Some(134));
    }
}
