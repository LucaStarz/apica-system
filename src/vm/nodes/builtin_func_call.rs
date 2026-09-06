use crate::utils::constants;
use crate::vm::evaluator::evaluator::Evaluator;
use crate::vm::evaluator::builtin_function_evaluation::{evaluate_display_text_at, evaluate_draw_sprite_at, evaluate_get_actual_formatted_datetime, evaluate_get_actual_milli_timestamp, evaluate_get_delta_time, evaluate_get_formatted_datetime, evaluate_get_spritesheet_columns, evaluate_get_spritesheet_frames, evaluate_get_spritesheet_rows, evaluate_get_system_language, evaluate_is_key, evaluate_load_app, evaluate_load_font, evaluate_load_spritesheet, evaluate_log, evaluate_quit_app, evaluate_set_clear_color, evaluate_set_resizable, evaluate_set_system_language, evaluate_set_title, evaluate_set_window_size, evaluate_unload_font, evaluate_unload_spritesheet, return_and_add_trace};
use crate::vm::snapshot::inputs::KeyState;
use crate::vm::nodes::node::{Node, NodeTrait};
use apica_common::bytecodes::builtin_function::ApicaBuiltinFunctionBytecode;
use apica_common::elements::element::Element;

pub struct NodeBuiltinFunctionCall {
    bytecode: ApicaBuiltinFunctionBytecode,
    parameters: Vec<Node>,
}

impl NodeBuiltinFunctionCall {
    pub fn new(bytecode: ApicaBuiltinFunctionBytecode, parameters: Vec<Node>) -> NodeBuiltinFunctionCall {
        NodeBuiltinFunctionCall { bytecode, parameters }
    }
}

impl NodeTrait for NodeBuiltinFunctionCall {
    fn evaluate(&self, evaluator: &mut Evaluator) -> Element {
        let parameters = self.parameters.iter()
            .map(|p| {
                let param = p.evaluate(evaluator);
                if param.is_error_or_control() { return return_and_add_trace(param, self.bytecode); }
                param
            }).collect::<Vec<Element>>();

        let result = match self.bytecode {
            ApicaBuiltinFunctionBytecode::LogInfo => evaluate_log(parameters, evaluator, constants::COLOR_INFO, '\0'),
            ApicaBuiltinFunctionBytecode::LognInfo => evaluate_log(parameters, evaluator, constants::COLOR_INFO, '\n'),
            ApicaBuiltinFunctionBytecode::LogSuccess => evaluate_log(parameters, evaluator, constants::COLOR_SUCCESS, '\0'),
            ApicaBuiltinFunctionBytecode::LognSuccess => evaluate_log(parameters, evaluator, constants::COLOR_SUCCESS, '\n'),
            ApicaBuiltinFunctionBytecode::LogWarning => evaluate_log(parameters, evaluator, constants::COLOR_WARNING, '\0'),
            ApicaBuiltinFunctionBytecode::LognWarning => evaluate_log(parameters, evaluator, constants::COLOR_WARNING, '\n'),
            ApicaBuiltinFunctionBytecode::LogError => evaluate_log(parameters, evaluator, constants::COLOR_ERROR, '\0'),
            ApicaBuiltinFunctionBytecode::LognError => evaluate_log(parameters, evaluator, constants::COLOR_ERROR, '\n'),

            ApicaBuiltinFunctionBytecode::IsKeyReleased => evaluate_is_key(parameters, evaluator, KeyState::Released),
            ApicaBuiltinFunctionBytecode::IsKeyPressed => evaluate_is_key(parameters, evaluator, KeyState::Pressed),
            ApicaBuiltinFunctionBytecode::IsKeyJustReleased => evaluate_is_key(parameters, evaluator, KeyState::JustReleased),
            ApicaBuiltinFunctionBytecode::IsKeyJustPressed => evaluate_is_key(parameters, evaluator, KeyState::JustPressed),

            ApicaBuiltinFunctionBytecode::QuitApp => evaluate_quit_app(parameters, evaluator),
            ApicaBuiltinFunctionBytecode::LoadApp => evaluate_load_app(parameters, evaluator),
            ApicaBuiltinFunctionBytecode::SetTitle => evaluate_set_title(parameters, evaluator),
            ApicaBuiltinFunctionBytecode::SetResizable => evaluate_set_resizable(parameters, evaluator),
            ApicaBuiltinFunctionBytecode::GetDeltaTime => evaluate_get_delta_time(parameters, evaluator),

            ApicaBuiltinFunctionBytecode::LoadSpritesheet2D => evaluate_load_spritesheet(parameters, evaluator),
            ApicaBuiltinFunctionBytecode::UnloadSpritesheet2D => evaluate_unload_spritesheet(parameters, evaluator),
            ApicaBuiltinFunctionBytecode::DrawSprite2DAt => evaluate_draw_sprite_at(parameters, evaluator),
            ApicaBuiltinFunctionBytecode::GetSpritesheet2DColumns => evaluate_get_spritesheet_columns(parameters, evaluator),
            ApicaBuiltinFunctionBytecode::GetSpritesheet2DRows => evaluate_get_spritesheet_rows(parameters, evaluator),
            ApicaBuiltinFunctionBytecode::GetSpritesheet2DFrames => evaluate_get_spritesheet_frames(parameters, evaluator),
            
            ApicaBuiltinFunctionBytecode::SetClearColor => evaluate_set_clear_color(parameters, evaluator),
            ApicaBuiltinFunctionBytecode::SetWindowSize => evaluate_set_window_size(parameters, evaluator),
            
            ApicaBuiltinFunctionBytecode::SetSystemLanguage => evaluate_set_system_language(parameters, evaluator),
            ApicaBuiltinFunctionBytecode::GetSystemLanguage => evaluate_get_system_language(parameters, evaluator),

            ApicaBuiltinFunctionBytecode::GetFormattedDateTime => evaluate_get_formatted_datetime(parameters),
            ApicaBuiltinFunctionBytecode::GetActualFormattedDateTime => evaluate_get_actual_formatted_datetime(parameters),

            ApicaBuiltinFunctionBytecode::LoadFont => evaluate_load_font(parameters, evaluator),
            ApicaBuiltinFunctionBytecode::UnloadFont => evaluate_unload_font(parameters, evaluator),
            ApicaBuiltinFunctionBytecode::DisplayTextAt => evaluate_display_text_at(parameters, evaluator),
            
            ApicaBuiltinFunctionBytecode::GetActualMilliTimestamp => evaluate_get_actual_milli_timestamp(parameters),
        };

        if result.is_error_or_control() {
            return_and_add_trace(result, self.bytecode)
        } else {
            result
        }
    }

    #[cfg(debug_assertions)]
    fn show(&self, indent: &mut String) {
        println!("{}NodeBuiltinFunctionCall<func: {:?}>", indent, self.bytecode);
        indent.push_str("  ");
        for param in self.parameters.iter() {
            param.show(indent);
        }

        indent.pop();
        indent.pop();
    }
}