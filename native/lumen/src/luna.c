#include <glib.h>
#include <luna-service2/lunaservice.h>
#include <stdlib.h>
#include <string.h>

typedef void (*lumen_luna_listener)(const char *reply, void *user);
typedef struct { lumen_luna_listener call; void *user; int once; } Listener;

/* 0: the app's own handle (its app id). 1: the media handle, named com.webos.media.client.<anything>, which the media service's
   role file lets load and play (docs/research/spikes.md, video under a native window). Both are served by the one bus thread. */
#define HANDLES 2
static GMainContext *context;
static LSHandle *handles[HANDLES];

static char *failure(LSError *error) {
    char *text = g_strdup_printf("%d %s", error->error_code, error->message ? error->message : "");
    LSErrorFree(error);
    return text;
}

static char *open_as(int which, const char *name) {
    LSError error;
    LSErrorInit(&error);
    if (!context) context = g_main_context_new();
    if (!LSRegister(name, &handles[which], &error)) { handles[which] = NULL; return failure(&error); }
    if (!LSGmainContextAttach(handles[which], context, &error)) { handles[which] = NULL; return failure(&error); }
    return NULL;
}

char *lumen_luna_open(const char *name) { return open_as(0, name); }
char *lumen_luna_open_named(const char *name) { return handles[1] ? NULL : open_as(1, name); }

static bool heard(LSHandle *sh, LSMessage *message, void *user) {
    (void)sh;
    Listener *listener = user;
    listener->call(LSMessageGetPayload(message), listener->user);
    if (listener->once) g_free(listener);
    return true;
}

/* token and listener (may be NULL) are given back for a subscription, so lumen_luna_cancel can end it and free its listener */
char *lumen_luna_send_via(int which, const char *uri, const char *payload, int subscribe, int timeout_ms, lumen_luna_listener call, void *user,
                          unsigned long *token_out, void **listener_out) {
    LSHandle *handle = which >= 0 && which < HANDLES ? handles[which] : NULL;
    if (!handle) return g_strdup("0 the bus is not open");
    LSError error;
    LSErrorInit(&error);
    Listener *listener = g_new(Listener, 1);
    listener->call = call;
    listener->user = user;
    listener->once = !subscribe;
    LSMessageToken token = 0;
    bool sent = subscribe ? LSCall(handle, uri, payload, heard, listener, &token, &error) : LSCallOneReply(handle, uri, payload, heard, listener, &token, &error);
    if (!sent) { g_free(listener); return failure(&error); }
    if (!subscribe && timeout_ms > 0) LSCallSetTimeout(handle, token, timeout_ms, NULL);
    if (token_out) *token_out = (unsigned long)token;
    if (listener_out) *listener_out = subscribe ? listener : NULL;
    return NULL;
}

char *lumen_luna_send(const char *uri, const char *payload, int subscribe, int timeout_ms, lumen_luna_listener call, void *user) {
    return lumen_luna_send_via(0, uri, payload, subscribe, timeout_ms, call, user, NULL, NULL);
}

void lumen_luna_cancel(int which, unsigned long token, void *listener) {
    LSHandle *handle = which >= 0 && which < HANDLES ? handles[which] : NULL;
    if (handle && token) {
        LSError error;
        LSErrorInit(&error);
        if (!LSCallCancel(handle, (LSMessageToken)token, &error)) LSErrorFree(&error);
    }
    g_free(listener);
}

void lumen_luna_wait(void) { if (context) g_main_context_iteration(context, TRUE); }
void lumen_luna_wake(void) { if (context) g_main_context_wakeup(context); }
void lumen_luna_free(char *text) { g_free(text); }
