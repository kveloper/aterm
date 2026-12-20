local visible = false
local overlay = mp.create_osd_overlay("ass-events")
local function clock(seconds)
    if not seconds then return "--:--" end
    local t = math.floor(seconds)
    return string.format("%02d:%02d:%02d", math.floor(t/3600), math.floor(t/60)%60, t%60)
end

local function draw()
    if not visible then return end
    local w,h = mp.get_osd_size()
    if w < 1 or h < 1 then return end
    overlay.res_x,overlay.res_y = w,h
    overlay.data = string.format("{\\an3\\pos(%d,%d)\\fs%d\\bord2}%s / %s",
        w-32,h-28,mp.get_property_number("osd-font-size", 10),
        clock(mp.get_property_number("time-pos")),clock(mp.get_property_number("duration")))
    overlay:update()
end

mp.register_script_message("toggle-time",function()
    visible = not visible
    if visible then draw() else overlay:remove() end
end)
mp.add_periodic_timer(0.25,draw)
