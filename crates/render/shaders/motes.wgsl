// A map's weather (motes.rs): snow, rain and fireflies, counted and coloured as its motes say. Generated from the instance index
// alone, in fields that follow the camera and wrap around it, so they cost no buffers and
// never run out.

struct Motes {
    // xyz: the fields' centre (below the camera's target); w: seconds
    centre: vec4f,
    // xyz camera right, up (billboards)
    right: vec4f,
    up: vec4f,
    // x snow count, y rain count, z the weather field's half size, w its height
    weather: vec4f,
    // rgb: the light falling on snow and rain (linear)
    weather_color: vec4f,
    // x firefly count, y the field's half size, z its height, w brightness
    fireflies: vec4f,
    // rgb: the snow's and the rain's tint, the fireflies' glow (linear)
    snow_color: vec4f,
    rain_color: vec4f,
    firefly_color: vec4f,
}

@group(1) @binding(0) var<uniform> motes: Motes;

fn hash3(n: u32) -> vec3f {
    var v = vec3u(n * 1664525u + 1013904223u, n * 22695477u + 1u, n * 1103515245u + 12345u);
    v = v * 1664525u + 1013904223u;
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    v ^= v >> vec3u(16u);
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    return vec3f(v & vec3u(0xffffu)) / 65535.0;
}

// The corner of a two-triangle quad for vertex 0…5, in −1…1.
fn corner(vertex: u32) -> vec2f {
    let corners = array<vec2f, 6>(
        vec2f(-1.0, -1.0), vec2f(1.0, -1.0), vec2f(1.0, 1.0),
        vec2f(-1.0, -1.0), vec2f(1.0, 1.0), vec2f(-1.0, 1.0),
    );
    return corners[vertex];
}

// A point of the field around `centre` with half size `half` that a mote at `seed`
// drifting by `drift` occupies: the field wraps, so motes stream through the view.
fn wrapped(seed: vec3f, drift: vec3f, centre: vec3f, half: vec3f) -> vec3f {
    let lo = centre - half;
    let q = fract((seed * 2.0 * half + drift - lo) / (2.0 * half));
    return lo + q * 2.0 * half;
}

// --- Weather: snow and rain ------------------------------------------------------------

struct WeatherOut {
    @builtin(position) clip: vec4f,
    @location(0) world: vec3f,
    @location(1) quad: vec2f,
    @location(2) alpha: f32,
    // 0 snow (a soft round flake), 1 rain (a thin streak)
    @location(3) @interpolate(flat) kind: f32,
}

// The weather's field round the camera's target: `fall` metres a second down, a breeze
// carrying it sideways. Returns the point and its fade towards the field's faces.
fn weather_point(seed: vec3f, drift: vec3f) -> vec4f {
    let height = motes.weather.w;
    let half = vec3f(motes.weather.z, height * 0.5, motes.weather.z);
    let centre = motes.centre.xyz + vec3f(0.0, height * 0.5, 0.0);
    let p = wrapped(seed, drift, centre, half);
    let edge = abs(p - centre) / half;
    let fade = 1.0 - smoothstep(0.75, 1.0, max(edge.x, max(edge.y, edge.z)));
    return vec4f(p, fade);
}

@vertex
fn vs_snow(@builtin(vertex_index) vertex: u32, @builtin(instance_index) index: u32) -> WeatherOut {
    let t = motes.centre.w;
    let seed = hash3(index * 7u + 31u);
    let seed2 = hash3(index * 7u + 57u);
    let phase = seed2 * 6.2831853;
    // Drifting down slowly, swaying, carried along by the breeze.
    let fall = 1.1 + 0.9 * seed2.x;
    let drift = vec3f(
        sin(t * 0.7 + phase.x) * 0.9 + t * 0.55,
        -t * fall,
        cos(t * 0.5 + phase.y) * 0.7 + t * 0.25,
    );
    let q = weather_point(seed, drift);
    let p = q.xyz;
    // A few pixels across whatever its distance, bigger flakes nearer.
    let distance = length(p - frame.eye.xyz);
    let size = clamp(distance * (0.0012 + 0.0012 * seed.z), 0.03, 0.16);
    let c = corner(vertex);
    var out: WeatherOut;
    out.world = p + (motes.right.xyz * c.x + motes.up.xyz * c.y) * size;
    out.clip = frame.view_proj * vec4f(out.world, 1.0);
    out.quad = c;
    // Flakes right before the lens fade, so none blot out the view.
    out.alpha = q.w * (0.5 + 0.4 * seed.y) * smoothstep(6.0, 18.0, distance);
    out.kind = 0.0;
    return out;
}

@vertex
fn vs_rain(@builtin(vertex_index) vertex: u32, @builtin(instance_index) index: u32) -> WeatherOut {
    let t = motes.centre.w;
    let seed = hash3(index * 11u + 13u);
    let seed2 = hash3(index * 11u + 71u);
    // Falling fast, slanted by the wind.
    let fall = 11.0 + 4.0 * seed2.x;
    let wind = vec3f(1.6, 0.0, 0.7);
    let drift = vec3f(t * wind.x, -t * fall, t * wind.z);
    let q = weather_point(seed, drift);
    let p = q.xyz;
    let velocity = normalize(vec3f(wind.x, -fall, wind.z));
    let view = normalize(p - frame.eye.xyz);
    let across = normalize(cross(velocity, view) + vec3f(0.0001, 0.0, 0.0));
    let distance = length(p - frame.eye.xyz);
    // A streak: as long as the drop falls in a frame or two, a pixel or two wide.
    let length = 0.9 + 0.5 * seed.z;
    let width = clamp(distance * 0.0011, 0.012, 0.25);
    let c = corner(vertex);
    var out: WeatherOut;
    out.world = p + velocity * c.y * length * 0.5 + across * c.x * width;
    out.clip = frame.view_proj * vec4f(out.world, 1.0);
    out.quad = c;
    out.alpha = q.w * (0.22 + 0.18 * seed.y) * smoothstep(1.0, 4.0, distance);
    out.kind = 1.0;
    return out;
}

@fragment
fn fs_weather(in: WeatherOut) -> SceneOut {
    var coverage: f32;
    var tint: vec3f;
    if (in.kind < 0.5) {
        // A soft round flake.
        let r = dot(in.quad, in.quad);
        coverage = pow(max(0.0, 1.0 - r), 1.5);
        tint = motes.snow_color.rgb;
    } else {
        // A streak, fading at its ends and edges.
        coverage = (1.0 - abs(in.quad.x)) * (1.0 - in.quad.y * in.quad.y);
        tint = motes.rain_color.rgb;
    }
    let alpha = coverage * in.alpha;
    if (alpha < 0.004) {
        discard;
    }
    let light = motes.weather_color.rgb * tint;
    return scene_out(vec4f(light, alpha), in.world);
}

// --- Fireflies (an enchanted forest) --------------------------------------------------

struct FireflyOut {
    @builtin(position) clip: vec4f,
    @location(0) world: vec3f,
    @location(1) quad: vec2f,
    @location(2) glow: f32,
}

@vertex
fn vs_firefly(@builtin(vertex_index) vertex: u32, @builtin(instance_index) index: u32) -> FireflyOut {
    let t = motes.centre.w;
    let seed = hash3(index * 13u + 41u);
    let seed2 = hash3(index * 13u + 89u);
    let phase = seed2 * 6.2831853;
    // In loose swarms of about nine round a slowly drifting centre, each wandering in
    // loops a metre or two wide, low over the ground round what the camera looks at;
    // the field wraps as the camera moves, so swarms and dark gaps alternate.
    let height = motes.fireflies.z;
    let half = vec3f(motes.fireflies.y, height * 0.5, motes.fireflies.y);
    let centre = motes.centre.xyz + vec3f(0.0, 4.0 + 0.4 + height * 0.5, 0.0);
    let wander = vec3f(
        sin(t * (0.21 + 0.17 * seed2.x) + phase.x) * 1.6 + sin(t * 0.53 + phase.z) * 0.5,
        sin(t * (0.33 + 0.2 * seed2.y) + phase.y) * 0.6,
        cos(t * (0.19 + 0.15 * seed2.z) + phase.z) * 1.6 + cos(t * 0.47 + phase.x) * 0.5,
    );
    let swarm = hash3((index / 9u) * 17u + 5u);
    let spread = (seed - vec3f(0.5)) * vec3f(9.0, 0.0, 9.0);
    let lift = vec3f(0.0, (seed.y - 0.5) * height, 0.0);
    let roam = vec3f(sin(t * 0.05 + swarm.x * 6.28) * 6.0, 0.0, cos(t * 0.04 + swarm.z * 6.28) * 6.0);
    let p = wrapped(vec3f(swarm.x, 0.5, swarm.z), spread + lift + roam + wander, centre, half);
    let edge = abs(p - centre) / half;
    let fade = 1.0 - smoothstep(0.7, 1.0, max(edge.x, edge.z));
    // Each blinks on its own rhythm: a slow glow up and down, dark between, so only some
    // are lit at a time.
    let rate = 0.35 + 0.45 * seed.x;
    let wave = 0.5 + 0.5 * sin(t * rate * 6.2831853 * 0.25 + phase.y);
    let blink = smoothstep(0.45, 1.0, wave);
    // A spark of a few pixels from the RTS camera, never a disc close to the lens.
    let distance = length(p - frame.eye.xyz);
    let size = clamp(distance * (0.0016 + 0.0008 * seed.z), 0.03, 0.25);
    let c = corner(vertex);
    var out: FireflyOut;
    out.world = p + (motes.right.xyz * c.x + motes.up.xyz * c.y) * size;
    out.clip = frame.view_proj * vec4f(out.world, 1.0);
    out.quad = c;
    // Most are faint, a few bright.
    let strength = 0.3 + 0.7 * seed2.x * seed2.x;
    out.glow = fade * blink * strength * smoothstep(4.0, 10.0, distance);
    if (out.glow < 0.002) {
        out.clip = vec4f(0.0, 0.0, -1.0, 1.0);
    }
    return out;
}

@fragment
fn fs_firefly(in: FireflyOut) -> SceneOut {
    let r = dot(in.quad, in.quad);
    if (r > 1.0) {
        discard;
    }
    // A whiter core in the weather's glow.
    let core = exp(-r * 22.0);
    let halo = exp(-r * 3.2) * 0.4;
    let gold = motes.firefly_color.rgb;
    let light = (gold * halo + mix(gold, vec3f(1.0, 0.95, 0.8), 0.6) * core) * in.glow * motes.fireflies.w;
    return scene_out_premultiplied(vec4f(light, 0.0), in.world);
}

