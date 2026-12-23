// واجهة C صغيرة فوق transcribe.cpp، تُبنى مكتبة منفصلة حتى لا تتعارض نسختها من ggml مع نسخة whisper.cpp.
#include "transcribe.h"
#include <cstdio>
#include <cstdint>

#define API extern "C" __declspec(dllexport)

static void quiet(transcribe_log_level lv, const char * msg, void *) {
    if (lv == TRANSCRIBE_LOG_LEVEL_ERROR && msg) { fprintf(stderr, "nano: %s\n", msg); }
}

API transcribe_session * mf_open(const char * path, int threads) {
    transcribe_log_set(quiet, nullptr);
    transcribe_model_load_params lp; transcribe_model_load_params_init(&lp);
    transcribe_session_params    sp; transcribe_session_params_init(&sp);
    lp.backend   = TRANSCRIBE_BACKEND_CPU;
    sp.n_threads = threads;
    transcribe_session * s = nullptr;
    const auto r = transcribe_open(path, &lp, &sp, &s);
    if (r != TRANSCRIBE_OK) { fprintf(stderr, "nano: open: %s\n", transcribe_status_string(r)); return nullptr; }
    return s;
}

// 0 = تم، 1 = أُلغي، غير ذلك خطأ. النص المقطوع عند الحد الأقصى يُقبل كما هو.
API int mf_run(transcribe_session * s, const float * pcm, int n, const char * lang, bool words, bool (*stop)(void *), void * data) {
    transcribe_run_params p; transcribe_run_params_init(&p);
    p.language   = lang;
    p.timestamps = words ? TRANSCRIBE_TIMESTAMPS_WORD : TRANSCRIBE_TIMESTAMPS_NONE;
    transcribe_set_abort_callback(s, stop, data);
    const auto r = transcribe_run(s, pcm, n, &p);
    if (r == TRANSCRIBE_ERR_ABORTED) { return 1; }
    if (r == TRANSCRIBE_OK || r == TRANSCRIBE_ERR_OUTPUT_TRUNCATED || r == TRANSCRIBE_ERR_OUTPUT_REPETITION) { return 0; }
    fprintf(stderr, "nano: run: %s\n", transcribe_status_string(r));
    return -1;
}

API const char * mf_text(transcribe_session * s) { return transcribe_full_text(s); }
API int mf_words(transcribe_session * s) { return transcribe_n_words(s); }
API const char * mf_word(transcribe_session * s, int i, int64_t * t0, int64_t * t1) {
    transcribe_word w; transcribe_word_init(&w);
    if (transcribe_get_word(s, i, &w) != TRANSCRIBE_OK) { return nullptr; }
    *t0 = w.t0_ms; *t1 = w.t1_ms;
    return w.text;
}
API void mf_close(transcribe_session * s) { transcribe_close(s); }
