/* Ask the same system libraries as the renderer what they saw at startup. */
#include <dlfcn.h>
#include <gtk/gtk.h>
#include <stdio.h>

int main(int argc, char **argv) {
    if (argc != 2 || !gtk_init_check(NULL, NULL)) {
        fputs("GTK probe needs a user plugin path and a display\n", stderr);
        return 2;
    }

    gchar *modules = NULL;
    g_object_get(gtk_settings_get_default(), "gtk-modules", &modules, NULL);
    printf("gtk-user-setting=%d\n", g_strcmp0(modules, "alfonso-probe-sentinel") == 0);
    g_free(modules);

    /* Load the runtime GStreamer library without needing its development package. */
    void *gst = dlopen("libgstreamer-1.0.so.0", RTLD_NOW | RTLD_LOCAL);
    if (!gst) {
        fputs(dlerror(), stderr);
        return 2;
    }
    void (*gst_init)(int *, char ***) = dlsym(gst, "gst_init");
    void *(*gst_registry_get)(void) = dlsym(gst, "gst_registry_get");
    GList *(*gst_registry_get_plugin_list)(void *) = dlsym(gst, "gst_registry_get_plugin_list");
    const char *(*gst_plugin_get_filename)(void *) = dlsym(gst, "gst_plugin_get_filename");
    void (*gst_plugin_list_free)(GList *) = dlsym(gst, "gst_plugin_list_free");
    if (!gst_init || !gst_registry_get || !gst_registry_get_plugin_list ||
        !gst_plugin_get_filename || !gst_plugin_list_free) {
        fputs("GStreamer probe could not find its registry API\n", stderr);
        return 2;
    }

    gst_init(NULL, NULL);
    int user = 0;
    int core = 0;
    GList *plugins = gst_registry_get_plugin_list(gst_registry_get());
    for (GList *item = plugins; item; item = item->next) {
        const char *file = gst_plugin_get_filename(item->data);
        if (file) {
            user |= g_strcmp0(file, argv[1]) == 0;
            core |= g_str_has_suffix(file, "/libgstcoreelements.so");
        }
    }
    gst_plugin_list_free(plugins);
    printf("gst-user-plugin=%d\ngst-coreelements=%d\n", user, core);
    return 0;
}
