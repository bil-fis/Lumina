//! Native implementations of the built-in methods.

mod collections;
mod console;
mod datetime;
mod compare;
mod environment;
mod exception;
mod io;
mod json;
mod math;
mod random;
mod string;
mod text;
mod time;
#[path = "type.rs"]
mod type_;

use lumina_runtime::HostFn;

/// Returns every host function in `host_fn_idx` order.
pub fn host_fns() -> Vec<HostFn> {
    vec![
        // String
        string::host_string_length as HostFn,
        string::host_string_concat as HostFn,
        string::host_string_toupper as HostFn,
        string::host_string_tolower as HostFn,
        string::host_string_substring as HostFn,
        // Console
        console::host_console_writeline_string as HostFn,
        console::host_console_writeline_int as HostFn,
        console::host_console_writeline_empty as HostFn,
        console::host_console_write_string as HostFn,
        console::host_console_write_int as HostFn,
        console::host_console_readline as HostFn,
        // Math
        math::host_math_sqrt as HostFn,
        math::host_math_abs_double as HostFn,
        math::host_math_abs_int as HostFn,
        // List
        collections::host_list_init as HostFn,
        collections::host_list_add as HostFn,
        collections::host_list_get as HostFn,
        collections::host_list_set as HostFn,
        collections::host_list_count as HostFn,
        collections::host_list_clear as HostFn,
        collections::host_list_index_of as HostFn,
        collections::host_list_contains as HostFn,
        collections::host_list_remove as HostFn,
        collections::host_list_remove_at as HostFn,
        collections::host_list_insert as HostFn,
        // Map
        collections::host_map_init as HostFn,
        collections::host_map_get as HostFn,
        collections::host_map_set as HostFn,
        collections::host_map_contains_key as HostFn,
        collections::host_map_remove as HostFn,
        collections::host_map_count as HostFn,
        collections::host_map_clear as HostFn,
        collections::host_map_keys as HostFn,
        collections::host_map_values as HostFn,
        // Set
        collections::host_set_init as HostFn,
        collections::host_set_add as HostFn,
        collections::host_set_contains as HostFn,
        collections::host_set_remove as HostFn,
        collections::host_set_count as HostFn,
        collections::host_set_clear as HostFn,
        // Queue
        collections::host_queue_init as HostFn,
        collections::host_queue_enqueue as HostFn,
        collections::host_queue_dequeue as HostFn,
        collections::host_queue_peek as HostFn,
        collections::host_queue_count as HostFn,
        collections::host_queue_is_empty as HostFn,
        // Stack
        collections::host_stack_init as HostFn,
        collections::host_stack_push as HostFn,
        collections::host_stack_pop as HostFn,
        collections::host_stack_peek as HostFn,
        collections::host_stack_count as HostFn,
        collections::host_stack_is_empty as HostFn,
        // Console Object overload
        console::host_console_writeline_object as HostFn,
        // DateTime
        datetime::host_datetime_now as HostFn,
        datetime::host_datetime_utcnow as HostFn,
        datetime::host_datetime_to_string as HostFn,
        datetime::host_datetime_sub as HostFn,
        // TimeSpan
        datetime::host_timespan_total_seconds as HostFn,
        datetime::host_timespan_total_milliseconds as HostFn,
        datetime::host_timespan_total_minutes as HostFn,
        datetime::host_timespan_to_string as HostFn,
        // Text
        text::host_text_upper as HostFn,
        text::host_text_lower as HostFn,
        text::host_text_trim as HostFn,
        text::host_text_split as HostFn,
        text::host_text_join as HostFn,
        text::host_text_replace as HostFn,
        text::host_text_contains as HostFn,
        text::host_text_starts_with as HostFn,
        text::host_text_ends_with as HostFn,
        text::host_text_substring as HostFn,
        text::host_text_format as HostFn,
        text::host_text_is_empty as HostFn,
        text::host_text_is_whitespace as HostFn,
        // IO.File
        io::host_file_read_all_text as HostFn,
        io::host_file_write_all_text as HostFn,
        io::host_file_exists as HostFn,
        io::host_file_delete as HostFn,
        io::host_file_copy as HostFn,
        io::host_file_move as HostFn,
        // IO.Dir
        io::host_dir_create as HostFn,
        io::host_dir_delete as HostFn,
        io::host_dir_exists as HostFn,
        io::host_dir_list as HostFn,
        io::host_dir_current as HostFn,
        // IO.Path
        io::host_path_join as HostFn,
        io::host_path_get_ext as HostFn,
        io::host_path_get_file_name as HostFn,
        io::host_path_get_dir as HostFn,
        // Time
        time::host_time_now as HostFn,
        time::host_time_utcnow as HostFn,
        time::host_time_sleep as HostFn,
        // Stopwatch
        time::host_stopwatch_start_new as HostFn,
        time::host_stopwatch_stop as HostFn,
        time::host_stopwatch_elapsed as HostFn,
        time::host_stopwatch_reset as HostFn,
        // Math float overload (appended to preserve existing indices)
        math::host_math_sqrt_float as HostFn,
        // Environment
        environment::host_environment_args as HostFn,
        environment::host_environment_exit as HostFn,
        environment::host_environment_get_env as HostFn,
        environment::host_environment_set_env as HostFn,
        environment::host_environment_current_dir as HostFn,
        environment::host_environment_is_windows as HostFn,
        environment::host_environment_is_linux as HostFn,
        environment::host_environment_is_mac as HostFn,
        environment::host_environment_platform_name as HostFn,
        // Text.SplitLines (appended to preserve existing indices)
        text::host_text_split_lines as HostFn,
        // System.Type
        type_::host_type_name as HostFn,
        type_::host_type_full_name as HostFn,
        type_::host_type_is_instance_of as HostFn,
        // Text.ParseInt / ParseFloat
        type_::host_text_parse_int as HostFn,
        type_::host_text_parse_float as HostFn,
        // Object.GetType
        type_::host_object_get_type as HostFn,
        // Console.ReadKey (line-buffered key press)
        console::host_console_readkey as HostFn,
        // Random.Next(min, max)
        random::host_random_next as HostFn,
        // Json (must match registry.rs host indices 115..=124)
        json::host_json_parse as HostFn,
        json::host_json_serialize as HostFn,
        json::host_json_get_string as HostFn,
        json::host_json_get_int as HostFn,
        json::host_json_get_double as HostFn,
        json::host_json_get_bool as HostFn,
        json::host_json_get as HostFn,
        json::host_json_get_array as HostFn,
        json::host_json_set as HostFn,
        json::host_json_type_of as HostFn,
        // Exception types
        exception::host_exception_init_default as HostFn,
        exception::host_exception_init_string as HostFn,
        exception::host_exception_get_message as HostFn,
        // Primitive CompareTo (host indices 128..=134)
        compare::host_int32_compareto as HostFn,
        compare::host_int64_compareto as HostFn,
        compare::host_float32_compareto as HostFn,
        compare::host_float64_compareto as HostFn,
        compare::host_bool_compareto as HostFn,
        compare::host_char_compareto as HostFn,
        compare::host_string_compareto as HostFn,
    ]
}
