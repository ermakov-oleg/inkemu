local T = require("conformance")

function on_load(ctx)
  T.value("capabilities.shake", ctx.capabilities.shake == true)
  T.type("device.shake", ctx.device.shake)
end
