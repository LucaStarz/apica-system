//! The interface drawn by the applications.

use apica_common::bytecodes::BuiltinFunctionBytecode;
use apica_common::operations::builtins::functions::{arg, extract_f64, float_value, uint_value};
use apica_common::results::{Element, OperationResult, Signal};
use crate::host::Host;
use crate::host::ui::{Widget, WidgetResult};
use super::arguments::{
    bool_value, boolean, finite, invalid, null, shape_lengths, string, text_value, texts, uint,
};

fn widget_result(result: Result<WidgetResult, String>, name: &str) -> OperationResult {
    match result.map_err(|reason| invalid("call", reason, name))? {
        WidgetResult::Nothing => null(),
        WidgetResult::Bool(value) => bool_value(value),
        WidgetResult::Number(value) => float_value(value),
        WidgetResult::Index(value) => uint_value(value),
        WidgetResult::Text(text, _) => text_value(text),
    }
}

/// The widgets.
pub(super) fn widget_functions(bytecode: BuiltinFunctionBytecode, args: &[Element], host: &mut dyn Host) -> OperationResult {
    use BuiltinFunctionBytecode as B;
    let name = &format!("{bytecode:?}");
    match bytecode {
        B::Button => {
            let [x, y, width, height] = shape_lengths(args, 0, 2, ["x", "y", "width", "height"], name)?;
            let text = string(args, 4, name)?;
            widget_result(host.run_widget(Widget::Button { rect: [x, y, width, height], text }), name)
        }
        B::Checkbox => {
            let position = (finite(args, 0, "x", name)?, finite(args, 1, "y", name)?);
            let (text, checked) = (string(args, 2, name)?, boolean(args, 3, name)?);
            widget_result(host.run_widget(Widget::Checkbox { position, text, checked }), name)
        }
        B::Slider => {
            let [x, y, width] = shape_lengths(args, 0, 2, ["x", "y", "width"], name)?;
            let value = finite(args, 3, "value", name)?;
            let (min, max) = (finite(args, 4, "min", name)?, finite(args, 5, "max", name)?);
            if min > max {
                return Err(apica_common::operations::builtins::functions::min_greater_than_max(min, max, name));
            }
            widget_result(host.run_widget(Widget::Slider { position: (x, y), width, value, range: (min, max) }), name)
        }
        B::ProgressBar => {
            let [x, y, width, height] = shape_lengths(args, 0, 2, ["x", "y", "width", "height"], name)?;
            let value = extract_f64(arg(args, 4, name)?, name)?;
            widget_result(host.run_widget(Widget::ProgressBar { rect: [x, y, width, height], value }), name)
        }
        B::TextInput => Err(invalid("call", "a text field changes a variable: it is run by the virtual machine", name)),
        B::Dropdown => {
            let id = string(args, 0, name)?;
            let [x, y, width] = shape_lengths(args, 1, 2, ["x", "y", "width"], name)?;
            let options = texts(args, 4, "options", name)?;
            let selected = uint(args, 5, name)?;
            widget_result(host.run_widget(Widget::Dropdown { id, position: (x, y), width, options: &options, selected }), name)
        }
        B::TabBar => {
            let [x, y, width] = shape_lengths(args, 0, 2, ["x", "y", "width"], name)?;
            let tabs = texts(args, 3, "tabs", name)?;
            let selected = uint(args, 4, name)?;
            widget_result(host.run_widget(Widget::TabBar { position: (x, y), width, tabs: &tabs, selected }), name)
        }
        B::BeginScrollArea => {
            let id = string(args, 0, name)?;
            let [x, y, width, height, content_height] =
                shape_lengths(args, 1, 2, ["x", "y", "width", "height", "content height"], name)?;
            widget_result(host.run_widget(Widget::BeginScrollArea { id, rect: [x, y, width, height], content_height }), name)
        }
        B::EndScrollArea => widget_result(host.run_widget(Widget::EndScrollArea), name),
        B::Tooltip => {
            let [x, y, width, height] = shape_lengths(args, 0, 2, ["x", "y", "width", "height"], name)?;
            let text = string(args, 4, name)?;
            widget_result(host.run_widget(Widget::Tooltip { rect: [x, y, width, height], text }), name)
        }
        _ => unreachable!("routed by the caller"),
    }
}

/// Runs `APICA::TextInput` with `text`, the text the variable holds: the text it holds after
/// the frame, and whether it changed.
pub fn text_input(args: &[Element], text: &str, host: &mut dyn Host) -> Result<(String, bool), Signal> {
    let name = "TextInput";
    let id = string(args, 0, name)?;
    let [x, y, width] = shape_lengths(args, 1, 2, ["x", "y", "width"], name)?;
    match host.run_widget(Widget::TextInput { id, position: (x, y), width, text }) {
        Ok(WidgetResult::Text(text, changed)) => Ok((text, changed)),
        Ok(_) => Ok((text.to_string(), false)),
        Err(reason) => Err(invalid("call", reason, name)),
    }
}
