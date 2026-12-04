ENTRY(_start)

SECTIONS
{
    . = 1M;

    .text : {
        *(.text .text.*)
    }

    .data : {
        *(.data .data.*)
    }

    .rodata : {
        *(.rodata .rodata.*)
    }

    .bss : {
        *(.bss .bss.*)
    }

    /* Page directory - must be 4KB aligned for x86 paging */
    . = ALIGN(4K);
    .page_directory : {
        *(.page_directory)
    }
    
    /* Page tables - each must be 4KB aligned for x86 paging */
    . = ALIGN(4K);
    .page_tables : {
        *(.page_tables)
    }

    /* Rust sections */
    .text.rust : {
        *(.text.rust*)
        *(.rodata.rust*)
    }

    /DISCARD/ : {
        *(.eh_frame)
        *(.eh_frame_hdr)
        *(.comment)
        *(.note)
    }
}
