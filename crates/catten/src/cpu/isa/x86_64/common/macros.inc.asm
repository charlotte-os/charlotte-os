.ifndef x86_64_MACROS
.set x86_64_MACROS, 1

.macro ASYNC_INT_PROLOGUE
//; save the needed registers and get a timestamp in rax
    push rax
    push rdx
    push rcx
    rdtsc
    shl rdx, 32
    or rax, rdx
//; increment the interrupt depth counter in the LP local data
    mov rcx, INTERRUPT_DEPTH_OFFSET
    inc word ptr gs:[rcx]
//; enable interrupts to allow higher priority interrupts to be handled
    sti
//; prep the environment for calling high level functions
    push rdi
    push rsi
    push r8
    push r9
    push r10
    push r11
    push rbp
    mov rbp, rsp
    and rsp, ~0xf
    cld
//; only the outermost interrupt should pause thread time tracking
    cmp word ptr gs:[rcx], 1
    jne 0f
    mov rdi, rax
    call pause_thread_time_tracking
0:
.endm

.macro ASYNC_INT_EPILOGUE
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
    pop rcx
    pop rdx
    pop rax
    iretq
.endm

.endif