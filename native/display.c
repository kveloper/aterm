#include <SDL3/SDL.h>
#include <SDL3_image/SDL_image.h>
#include <ft2build.h>
#include FT_FREETYPE_H
#include <hb-ft.h>
#include <hangul.h>
#include <stdint.h>

static SDL_Window *window;
static SDL_Renderer *renderer;
static FT_Library library;
static FT_Face face;
static hb_font_t *font;
static hb_buffer_t *buffer;
static int ascent;

typedef struct {
    SDL_Texture *texture;
    unsigned id;
    int left, top;
} Glyph;
static Glyph glyphs[1024];

const char *ui_open(const char *file, int size, int *width, int *height) {
    if (!SDL_Init(SDL_INIT_VIDEO)) return SDL_GetError();
    const SDL_DisplayMode *mode = SDL_GetCurrentDisplayMode(SDL_GetPrimaryDisplay());
    if (!mode) return SDL_GetError();
    window = SDL_CreateWindow("agentlab", mode->w, mode->h, SDL_WINDOW_FULLSCREEN);
    if (!window) return SDL_GetError();
    renderer = SDL_CreateRenderer(window, NULL);
    if (!renderer || !SDL_GetRenderOutputSize(renderer, width, height)) return SDL_GetError();
    SDL_HideCursor();
    SDL_StartTextInput(window);
    if (FT_Init_FreeType(&library) || FT_New_Face(library, file, 0, &face) ||
        FT_Set_Pixel_Sizes(face, 0, size)) return "FreeType: font load failed";
    ascent = face->size->metrics.ascender >> 6;
    font = hb_ft_font_create_referenced(face);
    buffer = hb_buffer_create();
    return NULL;
}

void ui_close(void) {
    hb_buffer_destroy(buffer);
    hb_font_destroy(font);
    FT_Done_Face(face);
    FT_Done_FreeType(library);
    SDL_zeroa(glyphs);
    SDL_DestroyRenderer(renderer);
    SDL_DestroyWindow(window);
    SDL_Quit();
}

void ui_rect(int x, int y, int w, int h, unsigned color) {
    SDL_SetRenderDrawColor(renderer, color >> 16, color >> 8, color, 255);
    SDL_RenderFillRect(renderer, &(SDL_FRect){x,y,w,h});
}

static Glyph *lookup(unsigned id) {
    Glyph *g = &glyphs[id % SDL_arraysize(glyphs)];
    if (g->texture && g->id == id) return g;
    if (FT_Load_Glyph(face, id, FT_LOAD_RENDER | FT_LOAD_TARGET_NORMAL)) return NULL;
    FT_GlyphSlot slot = face->glyph;
    FT_Bitmap b = slot->bitmap;
    if (!b.width || !b.rows || b.pixel_mode != FT_PIXEL_MODE_GRAY) return NULL;
    SDL_Surface *s = SDL_CreateSurface(b.width, b.rows, SDL_PIXELFORMAT_RGBA32);
    if (!s) return NULL;
    for (unsigned i=0; i<b.rows; i++) {
        Uint8 *dst = (Uint8 *)s->pixels + i*s->pitch;
        for (unsigned j=0; j<b.width; j++,dst+=4) {
            dst[0] = dst[1] = dst[2] = 255;
            dst[3] = b.buffer[(int)i*b.pitch+j];
        }
    }
    if (g->texture) SDL_DestroyTexture(g->texture);
    *g = (Glyph){SDL_CreateTextureFromSurface(renderer,s), id, slot->bitmap_left, slot->bitmap_top};
    SDL_DestroySurface(s);
    return g->texture ? g : NULL;
}

// Rust passes a UTF-8 slice. All positions returned to the UI are in pixels.
int ui_text(const char *str, int len, int x, int y, unsigned color, bool draw) {
    hb_buffer_clear_contents(buffer);
    hb_buffer_add_utf8(buffer, str, len, 0, len);
    hb_buffer_guess_segment_properties(buffer);
    hb_shape(font, buffer, NULL, 0);
    unsigned count;
    hb_glyph_info_t *info = hb_buffer_get_glyph_infos(buffer, &count);
    hb_glyph_position_t *pos = hb_buffer_get_glyph_positions(buffer, NULL);
    int advance = 0;
    for (unsigned i=0; i<count; i++) {
        Glyph *g = draw ? lookup(info[i].codepoint) : NULL;
        if (g) {
            SDL_SetTextureColorMod(g->texture,color>>16,color>>8,color);
            SDL_FRect dest = {x + ((advance+pos[i].x_offset)>>6) + g->left,
                y + ascent - g->top - (pos[i].y_offset>>6),g->texture->w,g->texture->h};
            SDL_RenderTexture(renderer,g->texture,NULL,&dest);
        }
        advance += pos[i].x_advance;
    }
    return (advance+32)>>6;
}

SDL_Texture *ui_image(const char *file, int *w, int *h) {
    SDL_Surface *surface = IMG_Load(file);
    if (!surface) return NULL;
    // Camera photos can exceed the KMS renderer's maximum texture dimensions.
    int width, height;
    if (SDL_GetRenderOutputSize(renderer, &width, &height)) {
        int limit = (int)SDL_GetNumberProperty(SDL_GetRendererProperties(renderer),
            SDL_PROP_RENDERER_MAX_TEXTURE_SIZE_NUMBER, 0);
        if (limit > 0) {
            width = SDL_min(width, limit);
            height = SDL_min(height, limit);
        }
        if (surface->w > width || surface->h > height) {
            double scale = SDL_min((double)width / surface->w, (double)height / surface->h);
            SDL_Surface *small = SDL_ScaleSurface(surface,
                SDL_max(1, (int)(surface->w * scale)), SDL_max(1, (int)(surface->h * scale)),
                SDL_SCALEMODE_LINEAR);
            if (small) {
                SDL_DestroySurface(surface);
                surface = small;
            }
        }
    }
    SDL_Texture *t = SDL_CreateTextureFromSurface(renderer, surface);
    SDL_DestroySurface(surface);
    if (t) { *w = t->w; *h = t->h; }
    return t;
}

// The renderer owns these small textures until ui_close. A zero tint keeps the PNG colors.
SDL_Texture *ui_icon(const void *bytes, size_t length, unsigned tint) {
    SDL_IOStream *stream = SDL_IOFromConstMem(bytes, length);
    if (!stream) return NULL;
    SDL_Surface *source = IMG_Load_IO(stream, true);
    if (!source) return NULL;
    if (tint) {
        SDL_Surface *mask = SDL_ConvertSurface(source, SDL_PIXELFORMAT_RGBA32);
        SDL_DestroySurface(source);
        if (!mask) return NULL;
        for (int y=0; y<mask->h; y++) {
            Uint8 *pixel = (Uint8 *)mask->pixels + y*mask->pitch;
            for (int x=0; x<mask->w; x++,pixel+=4) {
                pixel[0] = tint>>16;
                pixel[1] = tint>>8;
                pixel[2] = tint;
            }
        }
        source = mask;
    }
    SDL_Texture *texture = SDL_CreateTextureFromSurface(renderer, source);
    SDL_DestroySurface(source);
    return texture;
}
void ui_blit(SDL_Texture *t, int x, int y, int w, int h) {
    SDL_RenderTexture(renderer,t,NULL,&(SDL_FRect){x,y,w,h});
}
void ui_present(void) { SDL_RenderPresent(renderer); }

// Return 1 for a key, 2 for committed UTF-8 text, 3 for a redraw.
int ui_event(char *out, int capacity, int timeout) {
    SDL_Event event;
    if (!SDL_WaitEventTimeout(&event,timeout)) return 0;
    if (event.type == SDL_EVENT_QUIT) {
        SDL_strlcpy(out,"quit",capacity);
        return 1;
    }
    if (event.type == SDL_EVENT_TEXT_INPUT) {
        if (SDL_GetModState() & (SDL_KMOD_ALT|SDL_KMOD_CTRL)) return 0;
        if ((SDL_GetModState() & SDL_KMOD_SHIFT) && !SDL_strcmp(event.text.text," ")) return 0;
        SDL_strlcpy(out,event.text.text,capacity);
        return 2;
    }
    if (event.type != SDL_EVENT_KEY_DOWN) return 3;
    SDL_Scancode scan = event.key.scancode;
    SDL_Keymod mod = event.key.mod;
    const char *key = SDL_GetScancodeName(scan);
    if (scan == SDL_SCANCODE_LANG1 || scan == SDL_SCANCODE_RALT) key = "hangul";
    if (scan == SDL_SCANCODE_VOLUMEUP) key = "volumeup";
    if (scan == SDL_SCANCODE_VOLUMEDOWN) key = "volumedown";
    if (scan == SDL_SCANCODE_KP_ENTER) key = "return";
    SDL_snprintf(out,capacity,"%s%s%s%s",
        (mod & SDL_KMOD_CTRL) ? "ctrl+" : "",
        (mod & SDL_KMOD_ALT) && scan != SDL_SCANCODE_RALT ? "alt+" : "",
        (mod & SDL_KMOD_SHIFT) && scan == SDL_SCANCODE_SPACE ? "shift+" : "", key);
    return 1;
}
