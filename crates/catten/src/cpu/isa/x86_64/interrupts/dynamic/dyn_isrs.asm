.code64
.text
.altmacro

.macro EMIT_DYN_ISR vector
    .global dyn_isr_\vector
dyn_isr_\vector:
    ASYNC_INT_PROLOGUE
    mov edi, \vector
    call dispatch_dynamic_interrupt
    call signal_eoi
    ASYNC_INT_EPILOGUE
.endm

.set .Ldyn_index, 0
.rept 220
    EMIT_DYN_ISR %.Ldyn_index
    .set .Ldyn_index, .Ldyn_index + 1
.endr

.purgem EMIT_DYN_ISR
.noaltmacro
