# R8 rules for the Core SDK. scripts/bindings/build-android.mjs packs this file
# into the AAR as proguard.txt, and apps/android applies it as well.
#
# The generated bindings call libapp_ffi through JNA's direct mapping. Only
# what JNA or JNI reaches by reflection or by name is kept; the rest of
# app.isctcompanion.core is shrunk and renamed like any other code.

# JNA binds each `external fun` of the library objects to the C symbol of the
# same name, and TlsVerifier.install is a JNI export named after its class.
-keepclasseswithmembernames class app.isctcompanion.core.** {
    native <methods>;
}

# Structures (RustBuffer, RustCallStatus, callback vtables): JNA reads their
# @FieldOrder, looks the fields up by those names, and instantiates them for
# return values and callback arguments.
-keepattributes RuntimeVisibleAnnotations
-keep class app.isctcompanion.core.** extends com.sun.jna.Structure {
    <init>(...);
    <fields>;
}

# Callbacks (vtable entries, future continuations): native code calls their
# single method through JNA's reflection, so nothing in Kotlin does.
-keep class app.isctcompanion.core.** implements com.sun.jna.Callback {
    <methods>;
}

# JNA publishes no consumer rules, and libjnidispatch.so resolves its classes,
# fields and methods by name.
-keep class com.sun.jna.** { *; }
-dontwarn java.awt.**
