" Vim/Neovim syntax for the EQ client scenario language. License: MIT.
if exists('b:current_syntax')
  finish
endif

syntax case match
syntax match eqscriptCommand /^\s*\zs\%(login\|wait_servers\|server\|wait_select\|select\|delete\|create\|create_refused\|wait_online\|wait_zone\|cross_zone\|travel_to\|abort_if\|runbook_mark\|wait_relocation\|wait_dead\|wait_text\|forget_text\|slash\|boat\|train_aa\|activate_aa\|aa_split\|accept_task\|decline_tasks\|remove_task\|task_history\|social\|gm\|chat\|drag\|resize\|press\|hold\|key_down\|key_up\|wheel\|look\|wait\|camera\|trace\|face\|move\|with_drops\|approach\|keep_away\|chase\|walk\|walk_to\|walk_exit\|give\|interact\|popup\|answer_sacrifice\|inspect_player\|raid_motd\|raid_note\|inspect_note\|inspect_link\|compose_link\|compose_owned_link\|click\|right_click\|click_with\|right_click_with\|hover\|hold_click\|report\|sound\|screenshot\|quit\)\>\ze\s*(/
syntax keyword eqscriptKeyword if elif else for in while break continue pass and or not def return
" The name a def line gives its function.
syntax match eqscriptDefinition /\%(^def\s\+\)\@<=\h\w*/
syntax match eqscriptKeyword /\<limit\ze\s*=/
syntax keyword eqscriptType int bool text
syntax keyword eqscriptConstant True False
syntax keyword eqscriptBuiltin known stale range item_name item_count is_bag bag_size bag_open seen_text
syntax match eqscriptField /\<\%(client\|zone\|player\|target\|cursor\|inventory\|chat\)\.[a-z_]\+\>/
syntax match eqscriptNumber /\<\d\+\%(\.\d\+\)\=\%([eE][-+]\=\d\+\)\=\>/
syntax match eqscriptOperator /[-+*/%=<>!,:()]/
syntax region eqscriptString start=/"/ skip=/\\./ end=/"/ oneline
syntax region eqscriptString start=/'/ skip=/\\./ end=/'/ oneline
" The first argument of a key action is a key or chord.
syntax match eqscriptKey /\%(^\s*\%(press\|hold\|key_down\|key_up\)\s*(\s*\)\@<=\(["']\)[^"']*\1/
syntax match eqscriptComment /#.*/ contains=eqscriptTodo,@Spell
syntax keyword eqscriptTodo TODO FIXME NOTE XXX contained

highlight default link eqscriptCommand Function
highlight default link eqscriptKeyword Statement
highlight default link eqscriptDefinition Function
highlight default link eqscriptType Type
highlight default link eqscriptConstant Constant
highlight default link eqscriptBuiltin Function
highlight default link eqscriptField Identifier
highlight default link eqscriptNumber Number
highlight default link eqscriptOperator Operator
highlight default link eqscriptString String
highlight default link eqscriptKey Special
highlight default link eqscriptComment Comment
highlight default link eqscriptTodo Todo

let b:current_syntax = 'eqscript'
