local workspaces = {}
local active_workspaces = {}
local focused_monitor = ""

function init() end

function metadata()
	return {
		subscriptions = { "hyprland" },
		styles = { "workspace" },
	}
end

-- A special workspace is a negative number on older Hyprland, and a name (a string) on 0.57.
local function has_special(id)
	return type(id) == "string" or (type(id) == "number" and id ~= 0)
end

-- Regular workspaces first, then numbered specials, then specials known only by name.
local function order_rank(id)
	if type(id) == "string" then
		return 2
	end
	return id > 0 and 0 or 1
end

function refresh()
	local hyprland = signals.hyprland
	if not hyprland then
		return
	end

	workspaces = hyprland.workspaces
	focused_monitor = hyprland.focused_monitor or ""
	active_workspaces = {}
	for _, m in ipairs(hyprland.monitors) do
		active_workspaces[m.name] = {
			active = m.active_workspace_id,
			special = m.special_workspace_id,
		}

		local found = false
		for _, ws in ipairs(workspaces) do
			if ws.id == m.active_workspace_id then
				found = true
				break
			end
		end
		if not found then
			table.insert(workspaces, {
				id = m.active_workspace_id,
				name = tostring(m.active_workspace_id),
				monitor = m.name,
			})
		end

		if has_special(m.special_workspace_id) then
			local found_sp = false
			for _, ws in ipairs(workspaces) do
				if ws.id == m.special_workspace_id then
					found_sp = true
					break
				end
			end
			if not found_sp then
				table.insert(workspaces, {
					id = m.special_workspace_id,
					name = "special",
					monitor = m.name,
				})
			end
		end
	end

	table.sort(workspaces, function(a, b)
		local rank_a, rank_b = order_rank(a.id), order_rank(b.id)
		if rank_a ~= rank_b then
			return rank_a < rank_b
		end
		if rank_a == 0 then
			return a.id < b.id
		end
		if rank_a == 1 then
			return a.id > b.id
		end
		return a.id < b.id
	end)
end

function render(monitor)
	local monitor_id = monitor.id or tostring(monitor)
	local active_ids = active_workspaces[monitor_id] or { active = -1 }

	local children = {}

	for _, ws in ipairs(workspaces) do
		if ws.monitor == monitor_id then
			local is_special = ws.name:match("^special:") or type(ws.id) == "string" or ws.id < 0
			local label = ws.name:match("^special:(.*)") or ws.name
			if label == "" or label == tostring(ws.id) then
				if is_special then
					label = "special"
				end
			end

			-- Id -1 is Hyprland's "no workspace", never an open special workspace.
			local special_open = has_special(active_ids.special) and active_ids.special ~= -1
			local active_ws = special_open and active_ids.special or active_ids.active
			local is_visible = (ws.id == active_ws)

			local exec_cmd
			if is_special then
				exec_cmd = "hyprctl dispatch 'hl.dsp.workspace.toggle_special(\"" .. label .. "\")'"
			else
				exec_cmd = "hyprctl dispatch 'hl.dsp.focus({ workspace = \"" .. ws.id .. "\"})'"
			end

			-- A special workspace's name has a colon, which an element id cannot hold.
			local item_id = "ws-" .. tostring(ws.id):gsub("[^%w_-]", "-")

			-- A narrow bar shows only the first character of a special workspace's name.
			local shown = label
			if is_special and bar.orientation == "vertical" then
				-- The first character, not the first byte, which can be half of one.
				shown = label:sub(1, (utf8.offset(label, 2) or #label + 1) - 1)
			end
			local text_node = ui.text({
				class = "label",
				text = shown,
			})

			local classes = "item"
			if is_visible then
				if focused_monitor == monitor_id then
					classes = "item active focused"
				else
					classes = "item active"
				end
			end

			table.insert(
				children,
				ui.flex({
					class = classes,
					id = item_id,
					key = item_id,
					on_click = ui.action.exec(exec_cmd),
					tooltip = ui.flex({
						class = "tooltip",
						children = {
							ui.text({ text = "Switch to workspace " .. label }),
						},
					}),
					children = { text_node },
				})
			)
		end
	end

	return ui.flex({
		class = "container",
		children = children,
	})
end
