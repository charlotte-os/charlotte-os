.code64

.macro IPI_PROLOGUE
    cli
    push rax
    push rdx
    push rcx
    rdtscp
    shl rdx, 32
    or rax, rdx
    mov rcx, INTERRUPT_DEPTH_OFFSET
    inc word ptr gs:[rcx]
//; Save RFLAGS and caller saved registers
    pushfq
    sti
    push rdi
    push rsi
    push r8
    push r9
    push r10
    push r11
//; Ensure the stack is 16 byte aligned
    push rbp
    mov rbp, rsp
    and rsp, ~0xf
    cld
//; Only the outermost interrupt should pause thread time tracking
    mov dx, word ptr gs:[rcx]
    cmp dx, 1
    jne 0f
    mov rdi, rax
    call pause_thread_time_tracking
0:
.endm

.macro IPI_EPILOGUE
/* IPIs are always level triggered so as not to be missed. Thus when the ISR runs we must signal
   end of interrupt to the local interrupt controller to ensure the ISR isn't called repeatedly
   ad infinitum
*/
    call signal_eoi
//; Only the outermost interrupt should resume thread time tracking
    mov rcx, INTERRUPT_DEPTH_OFFSET
    cli
    dec word ptr gs:[rcx]
    mov dx, word ptr gs:[rcx]
    cmp dx, 0
    jne 0f
    call cond_yield_lp
    call resume_thread_time_tracking
0:
    mov rsp, rbp
    pop rbp
    pop r11
    pop r10
    pop r9
    pop r8
    pop rsi
    pop rdi
    popfq
    pop rcx
    pop rdx
    pop rax
    sti
.endm

.section .text
.global isr_ipi_doorbell
isr_ipi_doorbell:
    IPI_PROLOGUE
    call ih_ipi_doorbell
    IPI_EPILOGUE
    iretq
