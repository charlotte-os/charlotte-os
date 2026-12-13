.code64

.section .text
.global isr_ipi_doorbell
isr_ipi_doorbell:
    ASYNC_INT_PROLOGUE
    call ih_ipi_doorbell
    call signal_eoi
    ASYNC_INT_EPILOGUE
