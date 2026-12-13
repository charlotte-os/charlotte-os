.code64

.section .text
.global isr_lapic_timer
isr_lapic_timer:
    ASYNC_INT_PROLOGUE
    call signal_eoi
    call process_events
    ASYNC_INT_EPILOGUE
