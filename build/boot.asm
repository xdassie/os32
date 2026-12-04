
; OS32 - Pure Assembly 32-bit Kernel
; Multiboot-compatible kernel for GRUB
; Assumes GRUB enters in 32-bit protected mode.

BITS 32

section .text align=4
global _start
global mb_header
global ring3_task_counter
global enable_paging_asm
extern rust_kernel_entry
extern rust_kernel_irq
extern validate_ring3_stack
extern rust_gpf_handler
extern rust_debug_handler
extern rust_display_hardware_status
extern PAGE_DIRECTORY

%define VGA_ATTR       0x0F
%define KERNEL_CS      0x08
%define KERNEL_DS      0x10
%define IDT_ENTRIES    48
%define VGA_MEMORY     0xB8000
%define TSS_SELECTOR   0x28
%define TSS_DF_SELECTOR 0x30

; Multiboot memory map types
%define MEM_MAP_AVAILABLE 0x1
%define MEM_MAP_RESERVED  0x2
%define MEM_MAP_ACPI_RECLAIMABLE 0x3
%define MEM_MAP_ACPI 0x4
%define MEM_MAP_BAD 0x5

; PIC ports
%define PIC1_CMD       0x20
%define PIC1_DATA      0x21
%define PIC2_CMD       0xA0
%define PIC2_DATA      0xA1

; ------------------------------------------------------------
; Register-label helpers
; ------------------------------------------------------------

pushreglabel_eax:
    mov esi, reg_eax
    ret
pushreglabel_ebx:
    mov esi, reg_ebx
    ret
pushreglabel_ecx:
    mov esi, reg_ecx
    ret
pushreglabel_edx:
    mov esi, reg_edx
    ret
pushreglabel_esi:
    mov esi, reg_esi
    ret
pushreglabel_edi:
    mov esi, reg_edi
    ret
pushreglabel_ebp:
    mov esi, reg_ebp
    ret
pushreglabel_esp:
    mov esi, reg_esp
    ret
pushreglabel_cs:
    mov esi, reg_cs
    ret
pushreglabel_ds:
    mov esi, reg_ds
    ret
pushreglabel_es:
    mov esi, reg_es
    ret
pushreglabel_fs:
    mov esi, reg_fs
    ret
pushreglabel_gs:
    mov esi, reg_gs
    ret
pushreglabel_ss:
    mov esi, reg_ss
    ret

; ------------------------------------------------------------
; Register-printing macros
; ------------------------------------------------------------

%macro PRINTREGS 0
    VGA_PRINT_REG32 eax, 0
    VGA_PRINT_REG32 ebx, 160
    VGA_PRINT_REG32 ecx, 320
    VGA_PRINT_REG32 edx, 480
    VGA_PRINT_REG32 esi, 640
    VGA_PRINT_REG32 edi, 800
    VGA_PRINT_REG32 ebp, 960
    VGA_PRINT_REG32 esp, 1120

    VGA_PRINT_REG16 cs, 1280
    VGA_PRINT_REG16 ds, 1440
    VGA_PRINT_REG16 es, 1600
    VGA_PRINT_REG16 fs, 1760
    VGA_PRINT_REG16 gs, 1920
    VGA_PRINT_REG16 ss, 2080
%endmacro

%macro VGA_PRINT_REG16 2
    pushad

    mov edi, VGA_MEMORY
    add edi, %2

    call pushreglabel_%1
    mov ecx, 4

%%printlabel:
    mov al, [esi]
    mov ah, VGA_ATTR
    stosw
    inc esi
    dec ecx
    jnz %%printlabel

    add edi, 8

    ; Preserve the original 16-bit register value.
    mov ax, %1
    movzx ebp, ax

    mov ebx, 4

%%digit:
    mov ecx, ebx
    dec ecx
    shl ecx, 2

    mov edx, ebp
    shr edx, cl
    and edx, 0x0F

    cmp edx, 9
    jbe %%numeric
    add dl, 'A' - 10
    jmp %%write

%%numeric:
    add dl, '0'

%%write:
    mov al, dl
    mov ah, VGA_ATTR
    stosw

    dec ebx
    jnz %%digit

    popad
%endmacro

%macro VGA_PRINT_REG32 2
    pushad

    mov edi, VGA_MEMORY
    add edi, %2

    call pushreglabel_%1
    mov ecx, 5

%%printlabel:
    mov al, [esi]
    mov ah, VGA_ATTR
    stosw
    inc esi
    dec ecx
    jnz %%printlabel

    add edi, 10

    mov ebp, %1
    mov ebx, 8

%%digit:
    mov ecx, ebx
    dec ecx
    shl ecx, 2

    mov edx, ebp
    shr edx, cl
    and edx, 0x0F

    cmp edx, 9
    jbe %%numeric
    add dl, 'A' - 10
    jmp %%write

%%numeric:
    add dl, '0'

%%write:
    mov al, dl
    mov ah, VGA_ATTR
    stosw

    dec ebx
    jnz %%digit

    popad
%endmacro

%macro VGA_PRINT 2
    pushad

    mov edi, VGA_MEMORY
    add edi, %2

    mov esi, %1
    mov ecx, 4

%%printlabel:
    mov al, [esi]
    mov ah, VGA_ATTR
    stosw
    inc esi
    dec ecx
    jnz %%printlabel

    mov ebx, 4

%%digit:
    mov ecx, ebx
    dec ecx
    shl ecx, 2

    mov edx, eax
    shr edx, cl
    and edx, 0x0F

    cmp edx, 9
    jbe %%numeric
    add dl, 'A' - 10
    jmp %%write

%%numeric:
    add dl, '0'

%%write:
    mov al, dl
    mov ah, VGA_ATTR
    stosw

    dec ebx
    jnz %%digit

    popad
%endmacro

; ------------------------------------------------------------
; Print IDT number at row 20 (offset = 20 * 160 = 3200)
; Input: al = IDT number
; ------------------------------------------------------------

PRINT_IDT_NUMBER:
    pushad

    mov edi, VGA_MEMORY
    add edi, 3200

    ; Print "IDT:" label
    mov byte [edi], 'I'
    mov byte [edi+1], VGA_ATTR
    inc edi
    inc edi

    mov byte [edi], 'D'
    mov byte [edi+1], VGA_ATTR
    inc edi
    inc edi

    mov byte [edi], 'T'
    mov byte [edi+1], VGA_ATTR
    inc edi
    inc edi

    mov byte [edi], ':'
    mov byte [edi+1], VGA_ATTR
    inc edi
    inc edi

    ; Print IDT number in hex (preserve original in bl)
    mov bl, al

    ; High nibble
    mov dl, bl
    shr dl, 4
    cmp dl, 9
    jbe .idt_high_numeric
    add dl, 'A' - 10
    jmp .idt_high_write
.idt_high_numeric:
    add dl, '0'
.idt_high_write:
    mov al, dl
    mov ah, VGA_ATTR
    stosw

    ; Low nibble
    mov dl, bl
    and dl, 0x0F
    cmp dl, 9
    jbe .idt_low_numeric
    add dl, 'A' - 10
    jmp .idt_low_write
.idt_low_numeric:
    add dl, '0'
.idt_low_write:
    mov al, dl
    mov ah, VGA_ATTR
    stosw

    popad
    ret

; ------------------------------------------------------------
; Print error code at bottom left (row 24, offset = 24 * 160 = 3840)
; Input: eax = error code
; ------------------------------------------------------------

PRINT_ERROR_CODE:
    VGA_PRINT err_label, 3840
    ret

; ------------------------------------------------------------
; Multiboot v1 header
; Keep this in the first 8 KiB of the loaded image.
; ------------------------------------------------------------

align 4
mb_header:
    dd 0x1BADB002
    dd 0
    dd -(0x1BADB002)

; ------------------------------------------------------------
; Kernel entry
; ------------------------------------------------------------

align 4
_start:
    cli
    ; Establish a valid stack immediately.
    mov esp, stack_top
    cld

    ; EBX contains multiboot info pointer (from GRUB)
    ; Parse memory map if present
    push ebx              ; Save multiboot info pointer
    mov eax, [ebx]        ; Load flags
    test eax, 0x0004      ; Test MEM_MAP flag
    jz .skip_mem_map

    ; Memory map is present - multiboot v1 offsets: 44=length, 48=addr
    mov eax, [ebx + 44]   ; mmap_length (offset 44)
    mov [memory_map_length], eax
    mov eax, [ebx + 48]   ; mmap_addr (offset 48)
    mov [memory_map_addr], eax

    ; Initialize usable memory bounds
    mov eax, 0xFFFFFFFF
    mov [usable_memory_start], eax
    xor eax, eax
    mov [usable_memory_end], eax

    ; Parse memory map entries
    xor ecx, ecx          ; entry count = 0
    mov edi, memory_map_buffer
    mov esi, [memory_map_addr]   ; esi = start of map
    mov ebx, esi          ; ebx = start of map
    add ebx, [memory_map_length]  ; ebx = end of map (start + length)
    xor edx, edx          ; edx = bytes written to buffer

.mem_map_loop:
    ; Check if we've reached end of map
    cmp esi, ebx
    jge .mem_map_done

    ; Check at least 4 bytes remain for size field
    mov eax, ebx
    sub eax, esi
    cmp eax, 4
    jl .mem_map_done

    ; Read entry size (first 4 bytes)
    mov eax, [esi]
    
    ; Validate: size field must be at least 20 (5*4 fields)
    cmp eax, 20
    jl .next_entry_size

    ; Validate: entry fits within remaining map
    add eax, 4            ; size field + data
    cmp eax, ebx
    ja .next_entry_size   ; Entry extends past map end

    ; Check buffer capacity (max 204 entries * 20 bytes = 4080)
    cmp edx, 4080
    jge .next_entry_size  ; Buffer full, skip remaining

    ; Copy entry to buffer (20 bytes: 5*4 fields, excluding size)
    mov eax, [esi + 4]
    mov [edi], eax        ; base_addr_lo
    mov eax, [esi + 8]
    mov [edi + 4], eax    ; base_addr_hi
    mov eax, [esi + 12]
    mov [edi + 8], eax    ; length_lo
    mov eax, [esi + 16]
    mov [edi + 12], eax   ; length_hi
    mov eax, [esi + 20]
    mov [edi + 16], eax   ; type

    ; Check if this is available memory
    mov eax, [edi + 16]
    cmp eax, MEM_MAP_AVAILABLE
    jne .next_entry

    ; 32-bit only: skip if high bits set
    mov eax, [edi + 4]    ; base_addr_hi
    or eax, [edi + 12]    ; length_hi
    jnz .next_entry

    ; Track usable memory bounds
    mov eax, [edi]        ; base_addr_lo
    cmp eax, [usable_memory_start]
    jae .update_end
    mov [usable_memory_start], eax

.update_end:
    mov eax, [edi]        ; base_addr_lo
    add eax, [edi + 8]    ; length_lo
    cmp eax, [usable_memory_end]
    jbe .next_entry
    mov [usable_memory_end], eax

.next_entry:
    add edi, 20           ; Move buffer ptr (20 bytes per entry)
    add edx, 20           ; Track bytes written
.next_entry_size:
    mov eax, [esi]        ; Entry size (data bytes after size field)
    add eax, 4            ; Add 4 for size field itself
    add esi, eax          ; Move to next entry
    inc ecx
    jmp .mem_map_loop

.mem_map_done:
    mov [memory_map_count], ecx

    ; Abort if no usable memory found
    mov eax, [usable_memory_end]
    cmp eax, 0
    jne .skip_mem_map     ; Jump past abort if we have usable memory

.abort_no_memory:
    ; Display error message before halting
    pop ebx               ; Restore multiboot info pointer
    mov edi, VGA_MEMORY
    ; "NO USABLE MEMORY" at row 0, col 0 (each word: low=char, high=attr 0x07)
    mov word [edi + 0], 0x474E      ; 'N' attr
    mov word [edi + 2], 0x474F      ; 'O' attr
    mov word [edi + 4], 0x4720      ; ' ' attr
    mov word [edi + 6], 0x4755      ; 'U' attr
    mov word [edi + 8], 0x4753      ; 'S' attr
    mov word [edi + 10], 0x4741     ; 'A' attr
    mov word [edi + 12], 0x4742     ; 'B' attr
    mov word [edi + 14], 0x474C     ; 'L' attr
    mov word [edi + 16], 0x4745     ; 'E' attr
    mov word [edi + 18], 0x4720     ; ' ' attr
    mov word [edi + 20], 0x474D     ; 'M' attr
    mov word [edi + 22], 0x4745     ; 'E' attr
    mov word [edi + 24], 0x474D     ; 'M' attr
    mov word [edi + 26], 0x474F     ; 'O' attr
    mov word [edi + 28], 0x4752     ; 'R' attr
    mov word [edi + 30], 0x4759     ; 'Y' attr
    
    ; Halt
    cli
    .abort_loop:
    jmp .abort_loop

.skip_mem_map:
    pop ebx               ; Restore multiboot info pointer

    ; Install our GDT before using our own selectors.
    call setup_gdt

    ; Install an IDT before enabling normal interrupts.
    call setup_idt

    ; Clear VGA text buffer.
    mov edi, VGA_MEMORY
    mov ecx, 2000
    mov ax, 0x0720
    rep stosw

    ; Display boot message.
    mov esi, msg
    mov edi, VGA_MEMORY

.print_message:
    lodsb
    test al, al
    jz .start_animation

    mov ah, VGA_ATTR
    stosw
    jmp .print_message

.start_animation:
    mov word [ball_x], 0
    mov word [ball_y], 12
    mov word [ball_dx], 1

    mov ebp, 20

.animation_loop:
    ; Erase the previous ball position.
    movzx eax, word [ball_y]
    imul eax, 80
    movzx ebx, word [ball_x]
    add eax, ebx
    shl eax, 1

    mov edi, VGA_MEMORY
    add edi, eax
    mov word [edi], 0x0720

    ; Update horizontal position.
    mov ax, [ball_x]
    add ax, [ball_dx]

    cmp ax, 78
    jle .check_left

    mov ax, 78
    mov word [ball_dx], -1

.check_left:
    cmp ax, 0
    jge .store_x

    xor ax, ax
    mov word [ball_dx], 1

.store_x:
    mov [ball_x], ax

    ; Draw the ball at the new position.
    movzx eax, word [ball_y]
    imul eax, 80
    movzx ebx, word [ball_x]
    add eax, ebx
    shl eax, 1

    mov edi, VGA_MEMORY
    add edi, eax
    mov word [edi], 0x0FB0

    ; Animation delay.
    mov ecx, 5000000

.delay_loop:
    dec ecx
    jnz .delay_loop

    dec ebp
    jnz .animation_loop

    jmp kernel

; ------------------------------------------------------------
; GDT setup
;
; GDTR format in 32-bit mode:
;   offset +0: 16-bit limit
;   offset +2: 32-bit linear base
;
; Selectors:
;   0x00 = null
;   0x08 = ring 0 code
;   0x10 = ring 0 data
; ------------------------------------------------------------

setup_gdt:
    cli

    ; ============================================================
    ; MAIN TSS
    ; ============================================================

    ; Ring-0 stack used when entering the kernel from ring 3.
    mov dword [tss + 4], ring0_stack_top
    mov word  [tss + 8], KERNEL_DS

    ; Ring-1 stack (ESP1, SS1) - same as ring 0 for simplicity
    mov dword [tss + 12], ring0_stack_top
    mov word  [tss + 16], KERNEL_DS

    ; Ring-2 stack (ESP2, SS2) - same as ring 0 for simplicity
    mov dword [tss + 20], ring0_stack_top
    mov word  [tss + 24], KERNEL_DS

    ; CR3 (page directory) - 0 since paging is disabled
    mov dword [tss + 28], 0

    ; EIP - kernel entry point
    mov dword [tss + 32], rust_kernel_entry

    ; EFLAGS - reserved bit 1 set
    mov dword [tss + 36], 0x2

    ; General purpose registers - initialize to 0
    mov dword [tss + 40], 0   ; EAX
    mov dword [tss + 44], 0   ; ECX
    mov dword [tss + 48], 0   ; EDX
    mov dword [tss + 52], 0   ; EBX
    mov dword [tss + 56], 0   ; ESP (task switch uses this)
    mov dword [tss + 60], 0   ; EBP
    mov dword [tss + 64], 0   ; ESI
    mov dword [tss + 68], 0   ; EDI

    ; Segment registers (ES, CS, SS, DS, FS, GS)
    mov word [tss + 72], KERNEL_DS
    mov word [tss + 76], KERNEL_CS
    mov word [tss + 80], KERNEL_DS
    mov word [tss + 84], KERNEL_DS
    mov word [tss + 88], KERNEL_DS
    mov word [tss + 92], KERNEL_DS

    ; No LDT
    mov word [tss + 96], 0

    ; I/O bitmap starts beyond the TSS limit (no bitmap).
    mov word [tss + 102], 104

    ; Main TSS descriptor: GDT offset 40, selector 0x28.
    mov word [gdt_table + 40], 0x0067

    mov eax, tss
    mov word [gdt_table + 42], ax
    shr eax, 16
    mov [gdt_table + 44], al
    mov byte [gdt_table + 45], 0x89
    mov [gdt_table + 46], ah


    ; ============================================================
    ; DOUBLE-FAULT TSS
    ; ============================================================

    ; CR3: paging disabled.
    mov dword [tss_double_fault + 28], 0

    ; Initial instruction pointer.
    mov dword [tss_double_fault + 32], idt_handler_8

    ; Initial EFLAGS: reserved bit 1 set, IF clear.
    mov dword [tss_double_fault + 36], 0x2

    ; Dedicated double-fault stack.
    mov dword [tss_double_fault + 56], df_stack_top

    ; Segment registers.
    mov word [tss_double_fault + 72], KERNEL_DS
    mov word [tss_double_fault + 76], KERNEL_CS
    mov word [tss_double_fault + 80], KERNEL_DS
    mov word [tss_double_fault + 84], KERNEL_DS
    mov word [tss_double_fault + 88], KERNEL_DS
    mov word [tss_double_fault + 92], KERNEL_DS

    ; No LDT.
    mov word [tss_double_fault + 96], 0

    ; No I/O bitmap.
    mov word [tss_double_fault + 102], 104

    ; Double-fault TSS descriptor: GDT offset 48, selector 0x30.
    mov word [gdt_table + 48], 0x0067

    mov eax, tss_double_fault
    mov word [gdt_table + 50], ax
    shr eax, 16
    mov [gdt_table + 52], al
    mov byte [gdt_table + 53], 0x89
    mov [gdt_table + 54], ah
    mov word [gdt_buffer], gdt_end - gdt_table - 1
    mov dword [gdt_buffer + 2], gdt_table

    lgdt [gdt_buffer]

    ; Reload CS with a far jump.
    jmp KERNEL_CS:.reload_cs

.reload_cs:
    mov ax, KERNEL_DS
    mov ds, ax
    mov es, ax
    mov fs, ax
    mov gs, ax
    mov ss, ax

    ; Load main TSS
    mov ax, TSS_SELECTOR
    ltr ax

    ret

; ------------------------------------------------------------
; Special IDT handler for int 0x1 (debug exception) - calls Rust debug screen
; ------------------------------------------------------------

idt_handler_1:
    cli
    cld

    ; Priority 2: Reload kernel data segments before calling Rust handler
    ; Exception may occur from ring 3 with invalid DS/ES
    ; Rust code expects kernel data segment (0x10) for proper memory access
    mov ax, 0x10
    mov ds, ax
    mov es, ax

    ; Preserve original CPU exception-frame ESP
    mov esi, esp

    ; Determine the interrupted privilege level from CS.RPL
    test byte [esi + 8], 3
    jnz .debug_from_ring3

.debug_from_ring0:
    ; Same-privilege exception frame (no error code pushed for debug):
    ; [0]  EIP
    ; [4]  CS
    ; [8]  EFLAGS
    ;
    ; No previous ESP or SS was pushed by the CPU.

    push dword esi           ; original_esp
    push dword [esi + 0]     ; eip
    push dword [esi + 4]     ; cs
    push dword [esi + 8]     ; eflags
    push dword 0             ; esp (not pushed by CPU)
    push dword 0             ; ss (not pushed by CPU)
    push dword 0             ; error_code (debug has no error code)

    call rust_debug_handler
    add esp, 28

    ; Restore original exception-frame ESP
    mov esp, esi
    iretd

.debug_from_ring3:
    ; Privilege-transition exception frame (no error code for debug):
    ; [0]  EIP
    ; [4]  CS
    ; [8]  EFLAGS
    ; [12] Previous ESP
    ; [16] Previous SS

    push dword esi           ; original_esp
    push dword [esi + 0]     ; eip
    push dword [esi + 4]     ; cs
    push dword [esi + 8]     ; eflags
    push dword [esi + 12]    ; esp
    push dword [esi + 16]    ; ss
    push dword 0             ; error_code (debug has no error code)

    call rust_debug_handler
    add esp, 28

    ; Restore original exception-frame ESP
    mov esp, esi
    iretd


; ------------------------------------------------------------
; Special IDT handler for int 0x3 (breakpoint) - wait for keypress
; ------------------------------------------------------------

idt_handler_3:
    pushad
    cli
    cld

    ; Priority 2: Reload kernel data segments before accessing memory
    ; Exception may occur from ring 3 with invalid DS/ES
    ; VGA access requires kernel data segment (0x10)
    mov ax, 0x10
    mov ds, ax
    mov es, ax

    ; Wait for PS/2 keyboard output buffer to be full
.wait_for_key:
    in al, 0x64
    test al, 1
    jz .wait_for_key

    ; Read scancode from data port
    in al, 0x60

    ; Print "KEY:" label at row 20, col 0 (offset 3200)
    mov edi, VGA_MEMORY
    add edi, 3200

    mov byte [edi], 'K'
    mov byte [edi+1], VGA_ATTR
    inc edi
    inc edi

    mov byte [edi], 'E'
    mov byte [edi+1], VGA_ATTR
    inc edi
    inc edi

    mov byte [edi], 'Y'
    mov byte [edi+1], VGA_ATTR
    inc edi
    inc edi

    mov byte [edi], ':'
    mov byte [edi+1], VGA_ATTR
    inc edi
    inc edi

    ; Print scancode as 2 hex digits
    mov bl, al

    ; High nibble
    mov dl, bl
    shr dl, 4
    cmp dl, 9
    jbe .key_high_numeric
    add dl, 'A' - 10
    jmp .key_high_write
.key_high_numeric:
    add dl, '0'
.key_high_write:
    mov al, dl
    mov ah, VGA_ATTR
    stosw

    ; Low nibble
    mov dl, bl
    and dl, 0x0F
    cmp dl, 9
    jbe .key_low_numeric
    add dl, 'A' - 10
    jmp .key_low_write
.key_low_numeric:
    add dl, '0'
.key_low_write:
    mov al, dl
    mov ah, VGA_ATTR
    stosw
    popad
    iretd

; ------------------------------------------------------------
; IDT handler macro
; ------------------------------------------------------------

%macro IDT_HANDLER 1
idt_handler_%1:
    cli
    pushad
    cld
    ; Print IDT number at row 20
    mov al, %1
    call PRINT_IDT_NUMBER

    ; Save segment registers and load kernel data selector.
    xor eax, eax
    mov ax, ds
    push eax

    mov ax, KERNEL_DS
    mov ds, ax
    mov es, ax
    mov fs, ax
    mov gs, ax

    ; Handle error codes for vectors that push them
    ; Vectors 8, 10, 11, 12, 13, 14, 17 push CPU error codes on Pentium
    ; Error code is at [esp+36] after pushad + segment save (32 + 4 bytes)
%if %1 == 8 || %1 == 10 || %1 == 11 || %1 == 12 || %1 == 13 || %1 == 14 || %1 == 17
    mov eax, [esp + 36]
    call PRINT_ERROR_CODE
%endif

    PRINTREGS

    ; Restore the saved segment value and general registers.
    pop eax
    mov ds, ax
    mov es, ax
    mov fs, ax
    mov gs, ax

    popad

    ; Remove error code from stack if present (adjusts esp for iretd)
%if %1 == 8 || %1 == 10 || %1 == 11 || %1 == 12 || %1 == 13 || %1 == 14 || %1 == 17
    add esp, 4
%endif
    iretd

%endmacro

; Generate handlers for vectors 0-31
IDT_HANDLER 0
; IDT_HANDLER 1 - custom debug handler above
IDT_HANDLER 2
; IDT_HANDLER 3 - custom handler above
IDT_HANDLER 4
IDT_HANDLER 5
IDT_HANDLER 6
IDT_HANDLER 7
; Double fault handler - assembly only, no stack usage
; Writes 'D' in red to top-left of VGA and halts
idt_handler_8:
    ; Write 'D' (0x44) with red attribute (0x04) to VGA at (0,0)
    ; VGA memory at 0xB8000, each character is 2 bytes (char, attr)
    mov ax, 0xB800
    mov es, ax
    mov word [es:0x0000], 0x0444    ; 'D' with red attribute
    
    ; Halt system - infinite loop
    cli
.df_halt:
    hlt
    jmp .df_halt

IDT_HANDLER 9
IDT_HANDLER 10
IDT_HANDLER 11
IDT_HANDLER 12
; Custom GPF handler - assembly wrapper passes params to Rust
idt_handler_13:
    cli
    cld

    ; Priority 2: Reload kernel data segments before calling Rust handler
    ; Exception may occur from ring 3 with invalid DS/ES
    ; Rust code expects kernel data segment (0x10) for proper memory access
    mov ax, 0x10
    mov ds, ax
    mov es, ax

    ; Preserve original CPU exception-frame ESP.
    mov esi, esp

    ; Determine the interrupted privilege level from CS.RPL.
    test byte [esi + 8], 3
    jnz .from_ring3

.from_ring0:
    ; Same-privilege exception frame:
    ; [0]  error code
    ; [4]  EIP
    ; [8]  CS
    ; [12] EFLAGS
    ;
    ; No previous ESP or SS was pushed by the CPU.

    push dword esi
    push dword [esi + 4]
    push dword [esi + 8]
    push dword [esi + 12]
    push dword 0
    push dword 0
    push dword [esi]

    call rust_gpf_handler
    add esp, 28

    ; Restore original exception-frame ESP.
    mov esp, esi
    iretd

.from_ring3:
    ; Privilege-transition exception frame:
    ; [0]  error code
    ; [4]  EIP
    ; [8]  CS
    ; [12] EFLAGS
    ; [16] Previous ESP
    ; [20] Previous SS

    push dword esi
    push dword [esi + 4]
    push dword [esi + 8]
    push dword [esi + 12]
    push dword [esi + 16]
    push dword [esi + 20]
    push dword [esi]

    call rust_gpf_handler
    add esp, 28

    ; Restore original exception-frame ESP.
    mov esp, esi
    iretd
    
IDT_HANDLER 14
IDT_HANDLER 15
IDT_HANDLER 16
IDT_HANDLER 17
IDT_HANDLER 18
IDT_HANDLER 19
IDT_HANDLER 20
IDT_HANDLER 21
IDT_HANDLER 22
IDT_HANDLER 23
IDT_HANDLER 24
IDT_HANDLER 25
IDT_HANDLER 26
IDT_HANDLER 27
IDT_HANDLER 28
IDT_HANDLER 29
IDT_HANDLER 30
IDT_HANDLER 31

%macro IRQ_HANDLER 2
idt_handler_%1:
    cli
    cld

    ; Preserve interrupted general-purpose registers
    pushad

    ; ----------------------------------------
    ; Spurious IRQ7 detection (vector 0x27)
    ; ----------------------------------------
%if %1 = 0x27
    mov al, 0x0B
    out PIC1_CMD, al
    in al, PIC1_CMD
    test al, 0x80
    jz %%spurious_irq7
%endif

    ; ----------------------------------------
    ; Spurious IRQ15 detection (vector 0x2F)
    ; ----------------------------------------
%if %1 = 0x2F
    mov al, 0x0B
    out PIC2_CMD, al
    in al, PIC2_CMD
    test al, 0x80
    jz %%spurious_irq15
%endif

    ; Pass IRQ number = vector - 0x20
    push dword (%1 - 0x20)
    call rust_kernel_irq
    add esp, 4

    ; Send EOI after servicing the device
    mov al, 0x20
%if %1 >= 0x28
    out PIC2_CMD, al
%endif
    out PIC1_CMD, al

    jmp %%restore

    ; ----------------------------------------
    ; Spurious IRQ7: no EOI required
    ; ----------------------------------------
%%spurious_irq7:
    jmp %%restore

    ; ----------------------------------------
    ; Spurious IRQ15: master EOI only
    ; ----------------------------------------
%%spurious_irq15:
    mov al, 0x20
    out PIC1_CMD, al

%%restore:
    popad
    iretd
%endmacro

IRQ_HANDLER 32, 0   ; Timer
IRQ_HANDLER 33, 1   ; Keyboard
IRQ_HANDLER 34, 2   ; Cascade
IRQ_HANDLER 35, 3   ; COM2
IRQ_HANDLER 36, 4   ; COM1
IRQ_HANDLER 37, 5   ; LPT2
IRQ_HANDLER 38, 6   ; FDD
IRQ_HANDLER 39, 7   ; LPT1
IRQ_HANDLER 40, 8   ; RTC
IRQ_HANDLER 41, 9   ; Reserved
IRQ_HANDLER 42, 10  ; Reserved
IRQ_HANDLER 43, 11  ; Reserved
IRQ_HANDLER 44, 12  ; PS/2 Mouse
IRQ_HANDLER 45, 13  ; COPROC
IRQ_HANDLER 46, 14  ; ATA
IRQ_HANDLER 47, 15  ; ATA

; ------------------------------------------------------------
; IDT setup
;
; Each gate is 8 bytes:
;   +0: handler offset bits 0-15
;   +2: code selector
;   +4: reserved byte
;   +5: attributes (0x8E)
;   +6: handler offset bits 16-31
; ------------------------------------------------------------

%macro IDT_GATE 1
    mov eax, idt_handler_%1
    stosw
    mov ax, KERNEL_CS
    stosw
    mov al, 0
    stosb
    mov al, 0x8e
    stosb
    mov eax, idt_handler_%1
    shr eax, 16
    stosw
%endmacro

%macro IDT_TASK_GATE 2
    ; Task gate: points to TSS selector instead of handler address
    ; %1 = TSS selector, %2 = reserved (must be 0)
    mov ax, %1
    stosw
    mov ax, KERNEL_CS
    stosw
    mov al, 0
    stosb
    mov al, 0x85
    stosb
    mov ax, 0
    stosw
%endmacro

setup_idt:
    cli
    mov edi, idt_table

    IDT_GATE 0
    IDT_GATE 1
    IDT_GATE 2
    IDT_GATE 3
    IDT_GATE 4
    IDT_GATE 5
    IDT_GATE 6
    IDT_GATE 7
    IDT_GATE 8  ; Vector 8: Double fault - assembly only, writes to VGA and halts
    IDT_GATE 9
    IDT_GATE 10
    IDT_GATE 11
    IDT_GATE 12
    ; GPF handler - use assembly wrapper that passes params to Rust
    IDT_GATE 13
    IDT_GATE 14
    IDT_GATE 15
    IDT_GATE 16
    IDT_GATE 17
    IDT_GATE 18
    IDT_GATE 19
    IDT_GATE 20
    IDT_GATE 21
    IDT_GATE 22
    IDT_GATE 23
    IDT_GATE 24
    IDT_GATE 25
    IDT_GATE 26
    IDT_GATE 27
    IDT_GATE 28
    IDT_GATE 29
    IDT_GATE 30
    IDT_GATE 31
    IDT_GATE 32
    IDT_GATE 33
    IDT_GATE 34
    IDT_GATE 35
    IDT_GATE 36
    IDT_GATE 37
    IDT_GATE 38
    IDT_GATE 39
    IDT_GATE 40
    IDT_GATE 41
    IDT_GATE 42
    IDT_GATE 43
    IDT_GATE 44
    IDT_GATE 45
    IDT_GATE 46
    IDT_GATE 47

    ; IDTR limit and base.
    mov word [idt_ptr], idt_table_end - idt_table - 1
    mov dword [idt_ptr + 2], idt_table

    lidt [idt_ptr]
    ret

; ------------------------------------------------------------
; PIC initialization
; Remap PIC1 to 0x20-0x2F, PIC2 to 0x28-0x2F
; ------------------------------------------------------------

setup_pic:
    cli

    ; Save current masks
    in al, PIC1_DATA
    mov ah, al
    in al, PIC2_DATA
    mov bh, al

    ; Start initialization sequence (ICW1)
    mov al, 0x11
    out PIC1_CMD, al
    out PIC2_CMD, al

    ; Set vector offsets (ICW2)
    ; PIC1 -> 0x20, PIC2 -> 0x28
    mov al, 0x20
    out PIC1_DATA, al
    mov al, 0x28
    out PIC2_DATA, al

    ; Tell PICs we have 2 PICs (ICW3)
    mov al, 0x04
    out PIC1_DATA, al
    mov al, 0x02
    out PIC2_DATA, al

    ; ICW4: 8086 mode
    mov al, 0x01
    out PIC1_DATA, al
    out PIC2_DATA, al

    ; Restore masks
    mov al, ah
    out PIC1_DATA, al
    mov al, bh
    out PIC2_DATA, al

    ret

; Send EOI to PIC
send_eoi:
    mov al, 0x20
    out PIC1_CMD, al
    ; Check if IRQ from secondary PIC (IRQ 8-15 -> vectors 0x28-0x2F)
    ; For now, always send to both to be safe
    out PIC2_CMD, al
    ret

enable_paging_asm:
    cli

    ; Fetch the page-directory physical address.
    mov eax, [esp + 4]

    ; Reject an unaligned address rather than silently loading
    ; the wrong page directory into CR3.
    test eax, 0xFFF
    jnz .invalid_pd

    ; Load the page-directory base.
    mov cr3, eax

    ; Enable paging (CR0.PG).
    mov eax, cr0
    or  eax, 0x80000000
    mov cr0, eax

    ; Serialize instruction execution after enabling paging.
    jmp short .paging_enabled

.paging_enabled:
    ret

.invalid_pd:
    ; Invalid page-directory address: stop rather than continue
    ; with an unpredictable paging configuration.
    cli
    hlt
    jmp .invalid_pd

kernel:
    ; GDT and IDT have already been initialized.
    ; Initialize PIC before enabling interrupts.
    call setup_pic

    ; Pass memory map info to Rust kernel
    push dword [usable_memory_end]
    push dword [usable_memory_start]
    push dword memory_map_buffer
    call rust_kernel_entry
    add esp, 12

    ; Validate stack setup for ring 3 transition before iretd
    ; Pass ring3_stack_top as parameter to validate_ring3_stack()
    ; This function will halt if validation fails
    push dword ring3_stack_top   ; Parameter: ring 3 stack pointer
    call validate_ring3_stack
    add esp, 4                   ; Clean up parameter

    ; Display hardware status diagnostic and wait for keypress before ring 3
    call rust_display_hardware_status

    ; Launch ring 3 task by building iretd frame on kernel stack
    ; This properly transitions from ring 0 to ring 3
    ;
    ; Priority 1: Load data segment registers before IRETD to prevent null segments in ring 3
    ; When transitioning to ring 3, DS/ES/FS/GS are NOT automatically reloaded by CPU
    ; They retain their ring 0 selectors, which would cause GPF when accessed from ring 3
    ; We preload them with ring 3 data selector (0x23 = 0x20 | RPL 3) in the iretd frame
    ;
    ; Build iretd frame with segment registers
    ; The CPU will load these segments when returning to ring 3
    push dword 0x23              ; User SS (0x20 | RPL 3)
    push dword ring3_stack_top   ; User ESP
    pushfd                       ; Push current EFLAGS
    pop eax
    ; Priority 4: Disable interrupts initially to isolate privilege transition
    ; Comment out IF flag to prevent timer interrupts during initial ring 3 test
    or eax, 0x202                ; Ensure IF is set 
  ;  or eax, 0x100                ; Set TF (trap flag) - single-step to trigger debug exception
    push eax                     ; EFLAGS
    push dword 0x1B              ; User CS (0x18 | RPL 3)
    push dword ring3_task        ; User EIP
    iretd                         ; Transition to ring 3

; Ring 3 task - runs in user mode, increments counter
ring3_task:
    ; This code runs in ring 3 (user mode)
    ;
    ; Priority 1: Load data segment registers with ring 3 data selector
    ; When transitioning to ring 3 via IRETD, DS/ES/FS/GS retain their ring 0 values
    ; This causes GPF when trying to access memory from ring 3
    ; We must explicitly load them with ring 3 data selector (0x23 = 0x20 | RPL 3)
    mov ax, 0x23
    mov ds, ax
    mov es, ax
    mov fs, ax
    mov gs, ax
    
    ; Increment the shared counter
    inc dword [ring3_task_counter]
    ; Small delay to prevent counter overflow
    mov ecx, 1000
.ring3_delay:
    dec ecx
    jnz .ring3_delay
    ; Loop forever (timer interrupts will still work)
    jmp ring3_task

; ------------------------------------------------------------
; Read-only initialized data
; ------------------------------------------------------------

section .rodata align=8

msg:
    db "OS32 booted successfully!", 0

reg_eax: db "eax:", 0
reg_ebx: db "ebx:", 0
reg_ecx: db "ecx:", 0
reg_edx: db "edx:", 0
reg_esi: db "esi:", 0
reg_edi: db "edi:", 0
reg_ebp: db "ebp:", 0
reg_esp: db "esp:", 0

reg_cs: db "cs:", 0
reg_ds: db "ds:", 0
reg_es: db "es:", 0
reg_fs: db "fs:", 0
reg_gs: db "gs:", 0
reg_ss: db "ss:", 0

err_label: db "ERR:", 0

; ------------------------------------------------------------
; GDT descriptors
; These must exist in memory before LGDT executes.
; ------------------------------------------------------------

section .data align=8

gdt_table:
    dq 0x0000000000000000  ; 0x00: Null descriptor
    dq 0x00CF9A000000FFFF  ; 0x08: flat ring 0 code
    dq 0x00CF92000000FFFF  ; 0x10: flat ring 0 data
    dq 0x00CFFA000000FFFF  ; 0x18: flat ring 3 code
    dq 0x00CFF2000000FFFF  ; 0x20: flat ring 3 data
    ; 0x28: TSS descriptor - will be filled in at runtime
    dd 0x00000000          ; TSS low 32 bits (limit + base[0:23])
    dd 0x00000000          ; TSS high 32 bits (access + flags + base[24:31])
    ; 0x30: Double fault TSS descriptor - will be filled in at runtime
    dd 0x00000000          ; TSS-DF low 32 bits (limit + base[0:23])
    dd 0x00000000          ; TSS-DF high 32 bits (access + flags + base[24:31])
gdt_end:

; ------------------------------------------------------------
; Zero-initialized data
; ------------------------------------------------------------

section .bss align=4096

; Memory map storage (before stack allocations)
memory_map_addr:
    resd 1             ; Address of multiboot memory map
memory_map_length:
    resd 1             ; Total length of memory map
memory_map_buffer:
    resb 4096          ; Buffer for memory map entries (max ~200 entries)
memory_map_count:
    resd 1             ; Number of valid entries
usable_memory_start:
    resd 1             ; Start of usable memory region
usable_memory_end:
    resd 1             ; End of usable memory region

stack_bottom:
    resb 32768
stack_top:

; Ring-specific stacks (8KB each)
; Only ring 0 and ring 3 are used (no ring 1 or 2)
ring0_stack_bottom:
    resb 8192
ring0_stack_top:

ring3_stack_bottom:
    resb 8192
ring3_stack_top:

; Double fault handler stack (4KB)
; Used when double fault task gate triggers task switch
df_stack_bottom:
    resb 4096
df_stack_top:

; Ring 3 task counter - shared between ring 0 and ring 3
ring3_task_counter:
    resd 1

ball_x:
    resw 1

ball_y:
    resw 1

ball_dx:
    resw 1

; GDTR: 2-byte limit + 4-byte base.
gdt_buffer:
    resb 6

; IDTR: 2-byte limit + 4-byte base.
idt_ptr:
    resb 6

; 48 entries x 8 bytes per entry.
idt_table:
    resb 48 * 8
idt_table_end:

; TSS structure (Intel Manual Vol 3A, Table 3-8) - raw layout
tss:
    resb 104          ; TSS raw data (initialized at runtime)
tss_end:

; Double fault TSS structure - separate TSS for task gate
tss_double_fault:
    resb 104          ; TSS-DF raw data (initialized at runtime)
tss_double_fault_end:
