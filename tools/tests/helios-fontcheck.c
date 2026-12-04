#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <fontconfig/fontconfig.h>
#include <ft2build.h>
#include FT_FREETYPE_H
#include <stdio.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <unistd.h>

int main(void) {
    const char *directory = "/mnt/qt/share/fonts";
    const char *file = "/mnt/qt/share/fonts/LiberationSans-Regular.ttf";
    setvbuf(stdout, NULL, _IONBF, 0);
    DIR *stream = opendir(directory);
    int seen = 0;
    if (stream) {
        struct dirent *entry;
        errno = 0;
        while ((entry = readdir(stream)))
            seen |= !strcmp(entry->d_name, "LiberationSans-Regular.ttf");
    }
    printf("directory %s seen=%d errno=%d\n", directory, seen, errno);
    if (stream) closedir(stream);
    int fd = open(file, O_RDONLY);
    printf("open %s fd=%d errno=%d\n", file, fd, fd < 0 ? errno : 0);
    struct stat metadata;
    char magic[4];
    if (fd >= 0) {
        int rc = fstat(fd, &metadata);
        printf("fstat=%d size=%lld errno=%d\n", rc, rc ? -1LL : (long long)metadata.st_size, rc ? errno : 0);
        ssize_t count = read(fd, magic, sizeof magic);
        printf("read=%zd errno=%d\n", count, count < 0 ? errno : 0);
        void *map = mmap(NULL, 4, PROT_READ, MAP_PRIVATE, fd, 0);
        printf("map=%d errno=%d matches=%d\n", map != MAP_FAILED, map == MAP_FAILED ? errno : 0,
               map != MAP_FAILED && count == 4 && !memcmp(map, magic, 4));
        if (map != MAP_FAILED) munmap(map, 4);
        close(fd);
    }
    FT_Library library;
    FT_Face face;
    int rc = FT_Init_FreeType(&library);
    printf("FT_Init_FreeType=%d\n", rc);
    if (!rc) {
        rc = FT_New_Face(library, file, 0, &face);
        printf("FT_New_Face=%d\n", rc);
        if (!rc) {
            rc = FT_Set_Pixel_Sizes(face, 0, 18);
            printf("FT_Set_Pixel_Sizes=%d\n", rc);
            for (const char *letter = "A4"; *letter && !rc; ++letter) {
                unsigned index = FT_Get_Char_Index(face, *letter), ink = 0;
                int render = FT_Load_Glyph(face, index, FT_LOAD_RENDER);
                FT_Bitmap *bitmap = &face->glyph->bitmap;
                if (!render)
                    for (unsigned row = 0; row < bitmap->rows; ++row)
                        for (unsigned col = 0; col < bitmap->width; ++col)
                            ink += bitmap->buffer[(int)row * bitmap->pitch + col] != 0;
                printf("glyph=%c index=%u render=%d ink=%u\n", *letter, index, render, ink);
            }
            FT_Done_Face(face);
        }
        FT_Done_FreeType(library);
    }
    printf("FcInit=%d\n", FcInit());
    FcPattern *pattern = FcPatternCreate();
    FcObjectSet *objects = FcObjectSetBuild(FC_FAMILY, NULL);
    FcFontSet *fonts = FcFontList(NULL, pattern, objects);
    printf("faces=%d\n", fonts ? fonts->nfont : -1);
    if (fonts) {
        for (int idx = 0; idx < fonts->nfont; ++idx) {
            FcChar8 *family;
            if (!FcPatternGetString(fonts->fonts[idx], FC_FAMILY, 0, &family))
                printf("family=%s\n", family);
        }
        FcFontSetDestroy(fonts);
    }
    FcPatternAddString(pattern, FC_FAMILY, (const FcChar8 *)"Liberation Sans");
    FcConfigSubstitute(NULL, pattern, FcMatchPattern);
    FcDefaultSubstitute(pattern);
    FcResult result;
    FcPattern *match = FcFontMatch(NULL, pattern, &result);
    FcChar8 *family = NULL, *path = NULL;
    if (match) {
        FcPatternGetString(match, FC_FAMILY, 0, &family);
        FcPatternGetString(match, FC_FILE, 0, &path);
    }
    printf("match=%d family=%s file=%s\n", result, family ? (char *)family : "-", path ? (char *)path : "-");
    if (match) FcPatternDestroy(match);
    FcObjectSetDestroy(objects);
    FcPatternDestroy(pattern);
    FcFini();
    return 0;
}
