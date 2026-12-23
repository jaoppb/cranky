-- What a built-in widget says about its options.
local options = {}

-- The warning of an option whose value `widget` does not take: it is not `wanted`, so `kept`
-- stays. The widget passes it to `sys.log.warn` itself.
function options.rejected(widget, name, value, wanted, kept)
	return string.format("%s: option %s = %s is not %s; keeping %s", widget, name, tostring(value), wanted, tostring(kept))
end

return options
